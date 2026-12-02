---
version: 2.0
name: HUST QLĐT Portal System (Light Mode Only)
description: Official light-mode institutional design system for the Hanoi University of Science and Technology (HUST) Classroom & Laboratory Management Portal, modeled faithfully on live qldt.hust.edu.vn.
---

# HUST Classroom & Laboratory Management Portal — DESIGN.md

## Overview

The portal follows the exact light-mode visual identity of `qldt.hust.edu.vn`: a sticky 104px two-tier header (`38px` `#AA1D2B` crimson top strip + `66px` `#FFFFFF` navigation bar) bridged on the left by the official vertical HUST crest, a pure `#FFFFFF` working canvas (`max-width: 1360px`), Ant Design v5 card sub-tabs, single-header `#E0ECFF` sky-blue data tables, and a `#F2F6FC` institutional footer.

## Colors (Strictly Light Mode)

```yaml
colors:
  primary: "#CE1628"
  primary-hover: "#B91324"
  primary-active: "#94101D"
  primary-background: "#FDEDEE"
  primary-border: "#FBDADD"
  secondary-gold: "#F3C108"
  tertiary-blue: "#1A73E9"
  header-strip: "#AA1D2B"
  table-header: "#E0ECFF"
  table-header-border: "#CBDDF7"
  footer-background: "#F2F6FC"
  canvas: "#FFFFFF"
  surface-soft: "#F8F8F8"
  text-title: "#262626"
  text-content: "#3B3B3B"
  text-muted: "#646A7C"
  border-main: "#D9D9D9"
  border-outline: "#E6E6E6"
  border-liner: "#F0F0F0"
  border-strong: "#CCCCCC"
  success: "#19AB4F"
  warning: "#FA8C16"
  error: "#FF4D4F"
```

## Typography & Copy

- Primary UI family: self-hosted **Be Vietnam Pro** (400–700) with `font-variant-numeric: tabular-nums`.
- Monospace (`JetBrains Mono`) is limited to numeric door PINs and short ticket/reference codes.
- 100% natural bilingual Vietnamese & English parity (`VI` and `EN`), zero internal database/cryptography jargon, `DD/MM/YYYY` dates, and 24-hour times globally.
