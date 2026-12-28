# Resource library · 资源库

## 首屏方案

| 方案 | 打开后看见什么 | 取舍 |
| --- | --- | --- |
| A：压缩概览 | 一行模板入口和数量，再往下是两套目录 | 适合粗看全貌，找规则时仍需滚动 |
| B：紧凑切换栏（采用） | 模块、规则集、配置模板三个入口；下方只显示当前内容 | 不再同时展示两个目录，换来更直接的搜索和浏览 |

侧栏回答「我在哪个工作区」，切换栏回答「我要找哪种资源」。紫色只标识当前选择；再点当前项不重置页面。模板仍须解锁，订阅数据不参与本次调整。

Baseline: `483eb59b2`. In `gpui_ui/navigation.rs`, the overview leads with a Quick Start card whose only action opens Templates. The catalog then renders below it. The user preferred the compact switcher.

## Decision

Keep one library in the sidebar. Present Modules, Rulesets and Templates as peer destinations; open Modules first. Show the active destination's existing content immediately below the switcher. No welcome card, dashboard counters or duplicate lists. Keep the existing purple selection, wrapping controls, native navigation and locked template workflow.

## Acceptance

Open Library, switch to Rulesets, then Templates and back. Each selection must agree with the content and expose only one destination. Check Chinese and English labels, narrow windows, keyboard navigation and reduced motion. Do not change relay state, credential storage or resource generation.
