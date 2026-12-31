// SPDX-License-Identifier: GPL-2.0-only
#include <linux/module.h>
#include <linux/of.h>
#include <linux/platform_device.h>
#include <linux/pm.h>
#include "clover-boost.h"

static int clover_probe(struct platform_device *pdev)
{
	struct clover_port *p;
	int ret;

	ret = clover_boost_create(pdev, false, &p);
	if (ret)
		return ret;
	platform_set_drvdata(pdev, p);
	return clover_boost_enable(p, true);
}

static void clover_shutdown(struct platform_device *pdev)
{
	clover_boost_stop(platform_get_drvdata(pdev));
}

static int clover_suspend(struct device *dev)
{
	return clover_boost_suspend(dev_get_drvdata(dev));
}

static int clover_resume(struct device *dev)
{
	return clover_boost_resume(dev_get_drvdata(dev));
}

static DEFINE_SIMPLE_DEV_PM_OPS(clover_pm, clover_suspend, clover_resume);

static const struct of_device_id clover_match[] = {
	{ .compatible = "xiaomi,clover-pm660-usb" },
	{}
};
MODULE_DEVICE_TABLE(of, clover_match);

static struct platform_driver clover_driver = {
	.probe = clover_probe,
	.shutdown = clover_shutdown,
	.driver = {
		.name = "clover-port",
		.of_match_table = clover_match,
		.pm = pm_sleep_ptr(&clover_pm),
	},
};
module_platform_driver(clover_driver);

MODULE_DESCRIPTION("Xiaomi Clover LTE PM660 USB port");
MODULE_LICENSE("GPL");
