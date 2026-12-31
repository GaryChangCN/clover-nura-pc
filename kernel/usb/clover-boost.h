/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef CLOVER_BOOST_H
#define CLOVER_BOOST_H

#define CC_CONTROL 0x1368
#define CC_ROLE GENMASK(2, 0)
#define CC_UFP BIT(2)
#define CC_DISABLE BIT(0)

struct clover_port;
struct platform_device;
bool clover_source_allowed(void);
int clover_boost_create(struct platform_device *pdev, bool shared, struct clover_port **out);
int clover_boost_enable(struct clover_port *p, bool enable);
void clover_boost_resample(struct clover_port *p);
void clover_boost_stop(struct clover_port *p);
int clover_boost_suspend(struct clover_port *p);
int clover_boost_resume(struct clover_port *p);
#endif
