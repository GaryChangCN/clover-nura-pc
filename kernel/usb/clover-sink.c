// SPDX-License-Identifier: GPL-2.0-only
/*
 * Clover PM660 powered dock trial. TCPM is always a 5 V sink and owns
 * all PD signalling, including DR_SWAP. With explicit source=1 only,
 * the PM660 may independently detect a passive plug while TCPM is
 * unattached. No PD source, PR_SWAP, VCONN or high voltage PDO.
 */
#include <linux/interrupt.h>
#include <linux/module.h>
#include <linux/of.h>
#include <linux/platform_device.h>
#include <linux/regmap.h>
#include <linux/usb/tcpm.h>
#include "clover-boost.h"
#include "qcom_pmic_typec.h"
#include "qcom_pmic_typec_pdphy.h"

#define CC_SINK		0x130b
#define CC_STATUS	0x130e
#define CC_DFP		BIT(7)
#define CC_VBUS		BIT(6)
#define CC_ERROR	BIT(5)
#define CC_STABLE	BIT(4)
#define CC_REVERSE	BIT(1)
#define CC_ATTACHED	BIT(0)
#define CC_CONTROL	0x1368
#define CC_ROLE		GENMASK(2, 0)
#define CC_UFP		BIT(2)
#define CC_DISABLE	BIT(0)
#define USBIN_ICL	0x1370
#define OTG_CMD		0x1140
#define OTG_CFG		0x1153
#define PD_ENABLE	0x1746

struct clover_sink {
	struct pmic_typec pm;
	struct clover_port *otg;
	struct regmap *map;
	unsigned int initial_role;
	int irq;
	bool active;
};

static struct clover_sink *sink(struct tcpc_dev *tcpc)
{
	return container_of(tcpc_to_tcpm(tcpc), struct clover_sink, pm);
}

static int sink_init(struct tcpc_dev *tcpc)
{
	return regmap_update_bits(sink(tcpc)->map, CC_CONTROL, CC_ROLE, CC_UFP);
}

static int sink_vbus(struct tcpc_dev *tcpc)
{
	unsigned int v;
	int ret = regmap_read(sink(tcpc)->map, CC_STATUS, &v);

	return ret ? ret : (v & (CC_VBUS | CC_ERROR | CC_DFP)) == CC_VBUS;
}

static int sink_set_cc(struct tcpc_dev *tcpc, enum typec_cc_status cc)
{
	struct clover_sink *s = sink(tcpc);
	int ret;

	if (cc != TYPEC_CC_RD && cc != TYPEC_CC_OPEN)
		return -EOPNOTSUPP;
	/* Only SNK_UNATTACHED (Rd) may arm passive detection. In that state
	 * leave the PM660 in its native dual-role detector mode. Keep any
	 * boost off across TCPM reset and on every CC programming failure.
	 */
	ret = clover_boost_enable(s->otg, false);
	if (ret)
		return ret;
	ret = regmap_update_bits(s->map, CC_CONTROL, CC_ROLE,
				 cc == TYPEC_CC_OPEN ? CC_DISABLE : (s->otg ? 0 : CC_UFP));
	if (!ret && cc == TYPEC_CC_RD)
		ret = clover_boost_enable(s->otg, true);
	/*
	 * TCPM ignores CC interrupts during PORT_RESET. The PM660 may
	 * already see Rp when SNK_UNATTACHED reasserts Rd, so there will
	 * be no new edge. Queue a fresh sample, never a synthetic attach.
	 */
	if (!ret && cc == TYPEC_CC_RD && READ_ONCE(s->active)) {
		tcpm_cc_change(s->pm.tcpm_port);
		tcpm_vbus_change(s->pm.tcpm_port);
	}
	return ret;
}

static int sink_get_cc(struct tcpc_dev *tcpc, enum typec_cc_status *cc1,
		       enum typec_cc_status *cc2)
{
	unsigned int v, rp;
	int ret;
	enum typec_cc_status *active;

	*cc1 = *cc2 = TYPEC_CC_OPEN;
	ret = regmap_read(sink(tcpc)->map, CC_STATUS, &v);
	if (ret || (v & (CC_DFP | CC_ERROR | CC_STABLE | CC_ATTACHED)) !=
	    (CC_STABLE | CC_ATTACHED))
		return ret;
	/* Never hand an upstream attachment to TCPM while sourcing. */
	ret = clover_boost_enable(sink(tcpc)->otg, false);
	if (ret)
		return ret;
	ret = regmap_read(sink(tcpc)->map, CC_SINK, &rp);
	if (ret)
		return ret;
	active = v & CC_REVERSE ? cc2 : cc1;
	switch (rp & GENMASK(7, 5)) {
	case BIT(7):
		*active = TYPEC_CC_RP_DEF;
		break;
	case BIT(6):
		*active = TYPEC_CC_RP_1_5;
		break;
	case BIT(5):
		*active = TYPEC_CC_RP_3_0;
		break;
	}
	return 0;
}

static int sink_polarity(struct tcpc_dev *tcpc, enum typec_cc_polarity pol)
{
	/* The PM660 analog switch follows CC. Only USB2 D+/D- are wired. */
	return 0;
}

static int sink_vconn(struct tcpc_dev *tcpc, bool on)
{
	return on ? -EOPNOTSUPP : 0;
}

static int sink_set_vbus(struct tcpc_dev *tcpc, bool source, bool charge)
{
	/* The existing SMB2 driver controls the actual charger. */
	return source ? -EOPNOTSUPP : 0;
}

static int sink_limit(struct tcpc_dev *tcpc, u32 ma, u32 mv)
{
	unsigned int icl;
	int ret;

	if (!ma || !mv)
		return 0;
	if (mv != 5000)
		return -EINVAL;
	/* Only clamp the charger setting. Never raise it or override AICL. */
	ret = regmap_read(sink(tcpc)->map, USBIN_ICL, &icl);
	if (ret || icl <= min(ma, 1500U) / 25)
		return ret;
	return regmap_write(sink(tcpc)->map, USBIN_ICL, min(ma, 1500U) / 25);
}

static irqreturn_t sink_changed(int irq, void *data)
{
	struct clover_sink *s = data;

	clover_boost_resample(s->otg);
	tcpm_cc_change(s->pm.tcpm_port);
	tcpm_vbus_change(s->pm.tcpm_port);
	return IRQ_HANDLED;
}

static void stop_sink(struct clover_sink *s)
{
	struct pmic_typec *pm = &s->pm;

	if (s->otg)
		clover_boost_stop(s->otg);
	if (READ_ONCE(s->active)) {
		WRITE_ONCE(s->active, false);
		disable_irq(s->irq);
		pm->pdphy_stop(pm);
	}
	if (!IS_ERR_OR_NULL(pm->tcpm_port)) {
		tcpm_unregister_port(pm->tcpm_port);
		pm->tcpm_port = NULL;
	}
	regmap_clear_bits(s->map, PD_ENABLE, BIT(0));
	regmap_update_bits(s->map, CC_CONTROL, CC_ROLE, s->initial_role);
}

static void sink_remove(struct platform_device *pdev)
{
	struct clover_sink *s = platform_get_drvdata(pdev);

	stop_sink(s);
	fwnode_handle_put(s->pm.tcpc.fwnode);
}

static void sink_shutdown(struct platform_device *pdev)
{
	stop_sink(platform_get_drvdata(pdev));
}

static int sink_probe(struct platform_device *pdev)
{
	struct device *dev = &pdev->dev;
	struct clover_sink *s;
	struct pmic_typec *pm;
	unsigned int cmd, cfg, pd;
	int ret;
	u32 base;

	if (!of_machine_is_compatible("xiaomi,clover-lte") ||
	    of_property_read_u32_index(dev->of_node, "reg", 1, &base) || base != 0x1700)
		return -ENODEV;
	s = devm_kzalloc(dev, sizeof(*s), GFP_KERNEL);
	if (!s)
		return -ENOMEM;
	s->map = dev_get_regmap(dev->parent, NULL);
	if (!s->map)
		return -ENODEV;
	if (regmap_read(s->map, OTG_CMD, &cmd) || regmap_read(s->map, OTG_CFG, &cfg) ||
	    regmap_read(s->map, PD_ENABLE, &pd) ||
	    regmap_read(s->map, CC_CONTROL, &s->initial_role))
		return -EIO;
	if ((cmd & BIT(0)) || (cfg & GENMASK(1, 0)) || (pd & BIT(0)) ||
	    (s->initial_role & CC_ROLE))
		return -EBUSY;

	if (clover_source_allowed()) {
		ret = clover_boost_create(pdev, true, &s->otg);
		if (ret)
			return ret;
	}
	pm = &s->pm;
	pm->dev = dev;
	pm->tcpc.init = sink_init;
	pm->tcpc.get_vbus = sink_vbus;
	pm->tcpc.set_vbus = sink_set_vbus;
	pm->tcpc.set_vconn = sink_vconn;
	pm->tcpc.get_cc = sink_get_cc;
	pm->tcpc.set_cc = sink_set_cc;
	pm->tcpc.set_polarity = sink_polarity;
	pm->tcpc.set_current_limit = sink_limit;
	platform_set_drvdata(pdev, s);
	s->irq = platform_get_irq_byname(pdev, "type-c-change");
	if (s->irq < 0)
		return s->irq;
	ret = devm_request_threaded_irq(dev, s->irq, NULL, sink_changed,
					IRQF_ONESHOT | IRQF_NO_AUTOEN, "clover-sink", s);
	if (ret)
		return ret;
	ret = qcom_pmic_typec_pdphy_probe(pdev, pm, &pm8150b_pdphy_res, s->map, base);
	if (ret)
		return ret;
	pm->tcpc.fwnode = device_get_named_child_node(dev, "connector");
	if (!pm->tcpc.fwnode)
		return -EINVAL;

	pm->tcpm_port = tcpm_register_port(dev, &pm->tcpc);
	if (IS_ERR(pm->tcpm_port)) {
		ret = PTR_ERR(pm->tcpm_port);
		goto fail;
	}
	ret = pm->pdphy_start(pm, pm->tcpm_port);
	if (ret)
		goto fail;
	WRITE_ONCE(s->active, true);
	enable_irq(s->irq);
	sink_changed(s->irq, s);
	dev_info(dev, "5 V PD sink, passive OTG detection %s\n", s->otg ? "armed" : "disabled");
	return 0;
fail:
	sink_remove(pdev);
	return ret;
}

static int sink_suspend(struct device *dev)
{
	struct clover_sink *s = dev_get_drvdata(dev);

	return clover_boost_suspend(s->otg);
}

static int sink_resume(struct device *dev)
{
	struct clover_sink *s = dev_get_drvdata(dev);

	return clover_boost_resume(s->otg);
}

static DEFINE_SIMPLE_DEV_PM_OPS(sink_pm, sink_suspend, sink_resume);

static const struct of_device_id sink_match[] = {
	{ .compatible = "xiaomi,clover-pm660-usb" },
	{}
};

static struct platform_driver clover_sink_driver = {
	.probe = sink_probe,
	.remove = sink_remove,
	.shutdown = sink_shutdown,
	.driver = {
		.name = "clover-pd",
		.of_match_table = sink_match,
		.pm = pm_sleep_ptr(&sink_pm),
	},
};
module_platform_driver(clover_sink_driver);

MODULE_DESCRIPTION("Clover 5 V PD sink with optional autonomous passive USB2 OTG");
MODULE_LICENSE("GPL");
