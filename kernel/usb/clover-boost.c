// SPDX-License-Identifier: GPL-2.0-only
/*
 * Xiaomi Clover LTE, PM660 SMB2 Type-C port. The charger owns USBIN;
 * borrow input suspend only for the duration of local boost.
 * Register definitions and soft-start sequence based on Xiaomi's
 * clover-o-oss drivers/power/supply/qcom/{smb-reg.h,smb-lib.c}.
 */
#include <linux/delay.h>
#include <linux/interrupt.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/of.h>
#include <linux/platform_device.h>
#include <linux/pm.h>
#include <linux/regmap.h>
#include <linux/usb/role.h>
#include <linux/workqueue.h>

#include "clover-boost.h"

#define OTG_STATUS	0x1109
#define SOFTSTART_DONE	BIT(3)
#define OTG_RT		0x1110
#define OTG_FAULT	GENMASK(2, 0)
#define OTG_CMD		0x1140
#define OTG_ENABLE	BIT(0)
#define OTG_LIMIT	0x1152
#define LIMIT_MASK	GENMASK(2, 0)
#define OTG_CFG		0x1153
#define THERMAL_CUTOFF	BIT(5)
#define HW_SOURCE	BIT(1)
#define CONCURRENT	BIT(0)
#define OTG_ENG		0x11c0
#define HALT_EIGHTH	BIT(0)
#define OTG_SEC_ACCESS	0x11d0
#define CC_DFP		0x130c
#define RD_OPEN		BIT(3)
#define RD_RA		BIT(2)
#define CC_STATUS	0x130e
#define DFP		BIT(7)
#define VBUS		BIT(6)
#define VBUS_ERROR	BIT(5)
#define DEBOUNCED	BIT(4)
#define AUDIO		BIT(3)
#define VCONN_ERROR	BIT(2)
#define ATTACHED	BIT(0)
#define USBIN_RT	0x1310
#define PLUGIN		BIT(4)
#define USBIN_CMD	0x1340
#define SUSPEND_INPUT	BIT(0)

static bool source;
module_param(source, bool, 0400);
MODULE_PARM_DESC(source, "Allow PM660 boost on a confirmed Rd/Open or Rd/Ra attachment");

struct clover_port {
	struct device *dev;
	struct regmap *map;
	struct usb_role_switch *sw;
	struct delayed_work work;
	struct mutex lock;
	int cc_irq;
	bool enabled, stopped, suspended, fault, host, borrowed, boosting;
	bool shared, trying_sink, allow_passive;
	unsigned long cc_deadline;
	unsigned long settle;
	unsigned int saved_limit, saved_eng;
};

struct sample {
	unsigned int cc, dfp, input, fault;
};

static int sample_port(struct clover_port *p, struct sample *s)
{
	int ret;

	ret = regmap_read(p->map, CC_DFP, &s->dfp);
	if (!ret)
		ret = regmap_read(p->map, USBIN_RT, &s->input);
	if (!ret)
		ret = regmap_read(p->map, OTG_RT, &s->fault);
	if (!ret)
		ret = regmap_read(p->map, CC_STATUS, &s->cc);
	return ret;
}

static bool downstream(const struct sample *s)
{
	unsigned int partner = s->dfp & 0xf;

	/* Rd/Ra is a sink with a marked cable. Do not drive VCONN here. */
	return (s->cc & (DFP | DEBOUNCED | ATTACHED | AUDIO | VBUS_ERROR | VCONN_ERROR))
		== (DFP | DEBOUNCED | ATTACHED) &&
		(partner == RD_OPEN || partner == RD_RA) && !(s->fault & OTG_FAULT);
}

static bool can_start(const struct sample *s)
{
	return downstream(s) && !(s->cc & VBUS) && !(s->input & PLUGIN);
}

static int set_eighth(struct clover_port *p, unsigned int value)
{
	int ret = regmap_write(p->map, OTG_SEC_ACCESS, 0xa5);

	if (ret)
		return ret;
	return regmap_update_bits(p->map, OTG_ENG, HALT_EIGHTH, value);
}

static int release_power(struct clover_port *p)
{
	unsigned int cmd;
	int ret;

	if (!p->borrowed)
		return 0;
	/* Do not reconnect the input path unless boost is verifiably off. */
	ret = regmap_clear_bits(p->map, OTG_CMD, OTG_ENABLE);
	if (!ret)
		ret = regmap_read(p->map, OTG_CMD, &cmd);
	if (ret || (cmd & OTG_ENABLE))
		return ret ?: -EIO;
	p->boosting = false;
	ret = regmap_update_bits(p->map, OTG_LIMIT, LIMIT_MASK, p->saved_limit);
	if (!ret)
		ret = set_eighth(p, p->saved_eng);
	if (!ret)
		ret = regmap_clear_bits(p->map, USBIN_CMD, SUSPEND_INPUT);
	if (!ret)
		p->borrowed = false;
	return ret;
}

static int start_power(struct clover_port *p)
{
	struct sample s;
	unsigned int cfg, cmd, input, status;
	int ret, i;

	ret = regmap_read(p->map, OTG_CFG, &cfg);
	if (!ret)
		ret = regmap_read(p->map, OTG_CMD, &cmd);
	if (!ret)
		ret = regmap_read(p->map, USBIN_CMD, &input);
	if (!ret)
		ret = regmap_read(p->map, OTG_LIMIT, &p->saved_limit);
	if (!ret)
		ret = regmap_read(p->map, OTG_ENG, &p->saved_eng);
	if (ret)
		return ret;
	if (!(cfg & THERMAL_CUTOFF) || (cfg & (HW_SOURCE | CONCURRENT)) || (cmd & OTG_ENABLE) ||
	    (input & SUSPEND_INPUT))
		return -EBUSY;

	p->borrowed = true;
	ret = regmap_set_bits(p->map, USBIN_CMD, SUSPEND_INPUT);
	if (!ret)
		ret = set_eighth(p, HALT_EIGHTH);
	if (!ret)
		ret = regmap_clear_bits(p->map, OTG_LIMIT, LIMIT_MASK); /* 250 mA */
	if (!ret)
		ret = sample_port(p, &s);
	if (ret || !can_start(&s))
		return ret ?: -EAGAIN;
	ret = regmap_set_bits(p->map, OTG_CMD, OTG_ENABLE);
	if (ret)
		return ret;
	/* One soft-start attempt. Never increase the limit to clear a fault. */
	for (i = 0; i < 20; i++) {
		usleep_range(2000, 2500);
		ret = sample_port(p, &s);
		if (ret || !downstream(&s))
			return ret ?: -EIO;
		ret = regmap_read(p->map, OTG_STATUS, &status);
		if (ret)
			return ret;
		if (status & SOFTSTART_DONE) {
			ret = regmap_update_bits(p->map, OTG_LIMIT, LIMIT_MASK, 1); /* 500 mA */
			if (!ret)
				p->boosting = true;
			return ret;
		}
	}
	return -ETIMEDOUT;
}

static void device_mode(struct clover_port *p)
{
	int ret, i;

	for (i = 0; i < 3; i++) {
		ret = release_power(p);
		if (!ret)
			break;
		usleep_range(1000, 1500);
	}

	if (ret) {
		dev_err_ratelimited(p->dev, "cannot restore power path: %d\n", ret);
		p->fault = true;
	}
	if (p->host && !usb_role_switch_set_role(p->sw, USB_ROLE_DEVICE)) {
		p->host = false;
		dev_info(p->dev, "device role requested\n");
	}
}

/*
 * A powered dual-role hub can initially present Rd just like an unpowered
 * mouse. Give it a clean detach and a chance to source before borrowing
 * USBIN. TCPM handles Rp normally and disarms this work through
 * clover_boost_enable(false). Only a fresh, debounced Rd after returning
 * to DRP may go through the normal current-limited startup sequence.
 */
static int prefer_sink(struct clover_port *p)
{
	int ret;

	ret = regmap_update_bits(p->map, CC_CONTROL, CC_ROLE, CC_DISABLE);
	if (ret)
		return ret;
	msleep(40);
	ret = regmap_update_bits(p->map, CC_CONTROL, CC_ROLE, CC_UFP);
	if (ret) {
		regmap_update_bits(p->map, CC_CONTROL, CC_ROLE, 0);
		return ret;
	}
	p->trying_sink = true;
	p->cc_deadline = jiffies + msecs_to_jiffies(1000);
	mod_delayed_work(system_percpu_wq, &p->work, msecs_to_jiffies(1000));
	dev_info(p->dev, "checking for powered dock before passive OTG\n");
	return 0;
}

static void evaluate(struct work_struct *work)
{
	struct clover_port *p = container_of(to_delayed_work(work), struct clover_port, work);
	struct sample s;
	int ret;

	mutex_lock(&p->lock);
	if (p->stopped || p->suspended || !p->enabled)
		goto out;
	ret = sample_port(p, &s);
	if (ret)
		goto fail;
	dev_info_ratelimited(p->dev, "cc=%02x dfp=%02x input=%u fault=%x boost=%u\n",
			     s.cc, s.dfp, !!(s.input & PLUGIN), s.fault & OTG_FAULT, p->boosting);
	if (!(s.cc & (ATTACHED | VBUS)) && !(s.input & PLUGIN))
		p->fault = false;
	if ((s.cc & (VBUS_ERROR | VCONN_ERROR)) || (s.fault & OTG_FAULT))
		p->fault = true;
	if (p->trying_sink) {
		unsigned long now = jiffies;

		/* CC interrupts may advance the timer. Never shorten the Rd window. */
		if (time_before(now, p->cc_deadline)) {
			mod_delayed_work(system_percpu_wq, &p->work, p->cc_deadline - now);
			goto out;
		}
		ret = regmap_update_bits(p->map, CC_CONTROL, CC_ROLE, 0);
		if (ret)
			goto fail;
		p->trying_sink = false;
		p->allow_passive = !p->fault && !(s.cc & VBUS) && !(s.input & PLUGIN);
		p->cc_deadline = jiffies + msecs_to_jiffies(1500);
		mod_delayed_work(system_percpu_wq, &p->work, msecs_to_jiffies(250));
		goto out;
	}
	if (!downstream(&s) || p->fault || !source) {
		device_mode(p);
		goto out;
	}
	if (p->host) {
		unsigned int status;
		unsigned long now = jiffies;

		/* Role changes run asynchronously. Confirm once after startup. */
		if (time_before(now, p->settle)) {
			mod_delayed_work(system_percpu_wq, &p->work, p->settle - now);
			goto out;
		}
		ret = regmap_read(p->map, OTG_STATUS, &status);
		if (ret)
			goto fail;
		if (!(status & SOFTSTART_DONE) ||
		    usb_role_switch_get_role(p->sw) != USB_ROLE_HOST) {
			ret = -EIO;
			goto fail;
		}
		goto out;
	}
	if (!can_start(&s))
		goto out;
	if (p->shared && (!p->allow_passive || time_after_eq(jiffies, p->cc_deadline))) {
		p->allow_passive = false;
		ret = prefer_sink(p);
		if (ret)
			goto fail;
		goto out;
	}
	usleep_range(12000, 14000);
	ret = sample_port(p, &s);
	if (ret)
		goto fail;
	if (!can_start(&s))
		goto out;
	p->allow_passive = false;
	ret = start_power(p);
	if (ret)
		goto fail;
	ret = usb_role_switch_set_role(p->sw, USB_ROLE_HOST);
	if (ret)
		goto fail;
	p->host = true;
	p->settle = jiffies + msecs_to_jiffies(600);
	mod_delayed_work(system_percpu_wq, &p->work, msecs_to_jiffies(600));
	dev_info(p->dev, "host role requested, boost limit 500 mA\n");
	goto out;
fail:
	if (p->trying_sink) {
		regmap_update_bits(p->map, CC_CONTROL, CC_ROLE, 0);
		p->trying_sink = false;
	}
	p->allow_passive = false;
	p->fault = true;
	device_mode(p);
	dev_err_ratelimited(p->dev, "port error %d, detach before retry\n", ret);
out:
	mutex_unlock(&p->lock);
}

static irqreturn_t changed(int irq, void *data)
{
	struct clover_port *p = data;

	mutex_lock(&p->lock);
	if (!p->stopped) {
		if (irq != p->cc_irq) {
			p->fault = true;
			device_mode(p);
			dev_err_ratelimited(p->dev, "OTG fault interrupt\n");
		}
		mod_delayed_work(system_percpu_wq, &p->work, 0);
	}
	mutex_unlock(&p->lock);
	return IRQ_HANDLED;
}

void clover_boost_stop(struct clover_port *p)
{
	mutex_lock(&p->lock);
	p->stopped = true;
	device_mode(p);
	mutex_unlock(&p->lock);
	cancel_delayed_work_sync(&p->work);
}

static void cleanup(void *arg)
{
	struct clover_port *p = arg;

	clover_boost_stop(p);
	usb_role_switch_put(p->sw);
}

bool clover_source_allowed(void)
{
	return source;
}

/* For combined operation TCPM owns the CC interrupt. Its sink state
 * must relinquish the data path before we inspect a downstream plug.
 */
int clover_boost_enable(struct clover_port *p, bool enable)
{
	int ret = 0;

	if (!p)
		return 0;
	mutex_lock(&p->lock);
	p->enabled = enable && !p->stopped;
	if (!p->enabled) {
		p->trying_sink = false;
		p->allow_passive = false;
	}
	if (p->enabled)
		mod_delayed_work(system_percpu_wq, &p->work, 0);
	else if (p->borrowed || p->host) {
		device_mode(p);
		if (p->borrowed || p->host)
			ret = -EIO;
	}
	mutex_unlock(&p->lock);
	return ret;
}

void clover_boost_resample(struct clover_port *p)
{
	if (!p)
		return;
	mutex_lock(&p->lock);
	if (p->enabled && !p->stopped)
		mod_delayed_work(system_percpu_wq, &p->work, 0);
	mutex_unlock(&p->lock);
}

int clover_boost_create(struct platform_device *pdev, bool shared, struct clover_port **out)
{
	static const char * const events[] = { "type-c-change", "otg-fail", "otg-overcurrent" };
	struct device *dev = &pdev->dev;
	struct device_node *np;
	struct clover_port *p;
	int ret, irq, i;

	if (!of_machine_is_compatible("xiaomi,clover-lte"))
		return -ENODEV;
	p = devm_kzalloc(dev, sizeof(*p), GFP_KERNEL);
	if (!p)
		return -ENOMEM;
	p->dev = dev;
	p->shared = shared;
	p->map = dev_get_regmap(dev->parent, NULL);
	if (!p->map)
		return -ENODEV;
	np = of_parse_phandle(dev->of_node, "usb-controller", 0);
	if (!np)
		return -EINVAL;
	p->sw = usb_role_switch_find_by_fwnode(of_fwnode_handle(np));
	of_node_put(np);
	if (!p->sw)
		return -EPROBE_DEFER;
	mutex_init(&p->lock);
	INIT_DELAYED_WORK(&p->work, evaluate);
	p->stopped = true;
	p->cc_irq = -1;
	ret = devm_add_action_or_reset(dev, cleanup, p);
	if (ret)
		return ret;
	for (i = shared ? 1 : 0; i < ARRAY_SIZE(events); i++) {
		irq = platform_get_irq_byname(pdev, events[i]);
		if (irq < 0)
			return irq;
		if (!i)
			p->cc_irq = irq;
		ret = devm_request_threaded_irq(dev, irq, NULL, changed, IRQF_ONESHOT,
						events[i], p);
		if (ret)
			return ret;
	}
	mutex_lock(&p->lock);
	p->stopped = false;
	*out = p;
	mutex_unlock(&p->lock);
	return 0;
}

/* Until CC wake is validated, never suspend while sourcing a peripheral. */
int clover_boost_suspend(struct clover_port *p)
{
	if (!p)
		return 0;

	mutex_lock(&p->lock);
	if (p->borrowed) {
		mutex_unlock(&p->lock);
		return -EBUSY;
	}
	p->suspended = true;
	mutex_unlock(&p->lock);
	return 0;
}

int clover_boost_resume(struct clover_port *p)
{
	if (!p)
		return 0;

	mutex_lock(&p->lock);
	p->suspended = false;
	mod_delayed_work(system_percpu_wq, &p->work, 0);
	mutex_unlock(&p->lock);
	return 0;
}
