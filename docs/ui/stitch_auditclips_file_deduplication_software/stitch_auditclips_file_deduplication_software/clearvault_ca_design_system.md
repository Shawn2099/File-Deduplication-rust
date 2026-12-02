---
name: "ClearVault CA"
description: "Crisp white, cobalt-accented Windows desktop design system for CA firm file de-duplication."
---

## Overview

ClearVault CA is a Windows desktop file de-duplication application for Chartered Accountancy practices. The aesthetic is **pure white, fresh, and understated**—inspired by modern Windows 11 utility software and clean financial workspaces. Generous white space, hairline `#E0E3E5` dividers, and crisp cobalt (`#0037B0` / `#1D4ED8`) primary actions keep every step effortless and reassuring.

## Colors

- **Surface & Background:** Pure white (`#FFFFFF`) for the application window and cards, framed against a soft cool-grey desktop backdrop (`#F2F4F6`) and subtle `#E0E3E5` hairlines.
- **Primary (`#0037B0` / `#1D4ED8`):** Crisp cobalt reserved for primary actions (`Start Scan`, `Clean Selected`, `Save Settings`) and active selections.
- **Secondary (`#006C4A`):** Clean emerald for reclaimed storage metrics and completed scan states.

```yaml
colors:
  success: "#006C4A"
  warning: "#B45309"
  network-container: "#F3E8FF"
  on-network-container: "#6B21A8"
  light:
    primary: "#0037B0"
    on-primary: "#FFFFFF"
    primary-container: "#1D4ED8"
    on-primary-container: "#EFF6FF"
    secondary: "#006C4A"
    on-secondary: "#FFFFFF"
    secondary-container: "#D1FAE5"
    on-secondary-container: "#065F46"
    tertiary: "#334155"
    on-tertiary: "#FFFFFF"
    tertiary-container: "#F1F5F9"
    on-tertiary-container: "#1E293B"
    error: "#BA1A1A"
    on-error: "#FFFFFF"
    error-container: "#FFDAD6"
    on-error-container: "#93000A"
    background: "#F2F4F6"
    on-background: "#191C1E"
    surface: "#FFFFFF"
    surface-dim: "#E0E3E5"
    surface-bright: "#FFFFFF"
    surface-container-lowest: "#FFFFFF"
    surface-container-low: "#F8FAFC"
    surface-container: "#F1F5F9"
    surface-container-high: "#E2E8F0"
    surface-container-highest: "#CBD5E1"
    on-surface: "#0F172A"
    surface-variant: "#EFF6FF"
    on-surface-variant: "#475569"
    outline: "#64748B"
    outline-variant: "#E2E8F0"
    inverse-surface: "#0F172A"
    inverse-on-surface: "#F8FAFC"
    inverse-primary: "#93C5FD"
  dark:
    primary: "#93C5FD"
    on-primary: "#002682"
    primary-container: "#1D4ED8"
    on-primary-container: "#EFF6FF"
    secondary: "#6EE7B7"
    on-secondary: "#003825"
    secondary-container: "#065F46"
    on-secondary-container: "#D1FAE5"
    tertiary: "#CBD5E1"
    on-tertiary: "#0F172A"
    tertiary-container: "#1E293B"
    on-tertiary-container: "#F1F5F9"
    error: "#FFB4AB"
    on-error: "#690005"
    error-container: "#93000A"
    on-error-container: "#FFDAD6"
    background: "#0F172A"
    on-background: "#F1F5F9"
    surface: "#0F172A"
    surface-dim: "#0B1120"
    surface-bright: "#1E293B"
    surface-container-lowest: "#0B1120"
    surface-container-low: "#1E293B"
    surface-container: "#1E293B"
    surface-container-high: "#334155"
    surface-container-highest: "#475569"
    on-surface: "#F8FAFC"
    surface-variant: "#1E293B"
    on-surface-variant: "#94A3B8"
    outline: "#64748B"
    outline-variant: "#334155"
    inverse-surface: "#F8FAFC"
    inverse-on-surface: "#0F172A"
    inverse-primary: "#1D4ED8"
```

## Typography

ClearVault CA uses **Segoe UI** (with regular `400` and semibold `600`–`700` weights) for a crisp, native Windows desktop feel, paired with **Source Code Pro** for folder paths. Sizes are tuned for effortless readability without zooming: `30px` main headings, `20px` section headings, `18px` drive titles, and `14px`–`15px` supporting text. All numeric metrics, dates, and storage figures use `tabular-nums`.

```yaml
typography:
  display-lg:
    fontFamily: "Open Sans"
    fontSize: 36px
    fontWeight: 700
    lineHeight: 44px
    letterSpacing: -0.5px
  display-lg-mobile:
    fontFamily: "Open Sans"
    fontSize: 28px
    fontWeight: 700
    lineHeight: 34px
    letterSpacing: -0.25px
  headline-lg:
    fontFamily: "Open Sans"
    fontSize: 30px
    fontWeight: 600
    lineHeight: 38px
    letterSpacing: -0.25px
  headline-md:
    fontFamily: "Open Sans"
    fontSize: 20px
    fontWeight: 600
    lineHeight: 28px
    letterSpacing: -0.15px
  title-md:
    fontFamily: "Open Sans"
    fontSize: 18px
    fontWeight: 600
    lineHeight: 24px
    letterSpacing: 0px
  body-md:
    fontFamily: "Open Sans"
    fontSize: 15px
    fontWeight: 400
    lineHeight: 22px
    letterSpacing: 0px
  body-sm:
    fontFamily: "Open Sans"
    fontSize: 14px
    fontWeight: 400
    lineHeight: 20px
    letterSpacing: 0px
  label-lg:
    fontFamily: "Open Sans"
    fontSize: 16px
    fontWeight: 600
    lineHeight: 22px
    letterSpacing: 0px
  label-sm:
    fontFamily: "Open Sans"
    fontSize: 14px
    fontWeight: 600
    lineHeight: 18px
    letterSpacing: 0px
  mono-sm:
    fontFamily: "Source Code Pro"
    fontSize: 14px
    fontWeight: 500
    lineHeight: 20px
    letterSpacing: 0px
```

## Layout & Spacing

The Windows desktop window sits centered at `max-w-[1120px]` with a `44px` title bar, a clean top-right `Menu` button, and Windows caption controls. Inside, generous `24px`–`32px` padding and `16px` card gutters keep the workspace airy and uncluttered.

```yaml
spacing:
  gutter-xs: 4px
  gutter-sm: 8px
  gutter-md: 16px
  gutter-lg: 24px
  gutter-xl: 32px
  section: 40px
  page-margin: 24px
```

## Elevation & Depth

Clean pure white surfaces (`#FFFFFF`) separated by subtle `1px` `#E2E8F0` hairline borders and light `#F8FAFC` inset panels. No heavy shadows or dark fills.

## Shapes

Modern Windows 11 Fluent-inspired geometry: `8px` (`DEFAULT`) for buttons, inputs, and table rows; `12px` (`md`) for application window and cards; `9999px` (`full`) only for compact status badges and progress bars.

```yaml
rounded:
  sm: 4px
  DEFAULT: 8px
  md: 12px
  lg: 16px
  full: 9999px
```

## Motion & Micro-interaction

Fast, understated `100ms` state transitions on hover and selection. Nothing loops purely for decoration.

```yaml
motion:
  state-change:
    duration: 100ms
    delay: 0ms
    timingFunction: ease-out
  surface-enter:
    duration: 200ms
    delay: 0ms
    timingFunction: cubic-bezier(0.2, 0, 0, 1)
  surface-exit:
    duration: 150ms
    delay: 0ms
    timingFunction: cubic-bezier(0.3, 0, 1, 1)
```

## Voice & Content Strategy

- **Tone of voice:** Calm, direct, and professional—written for CA partners and audit staff.
- **Capitalisation:** Sentence case for headings, form labels, and table headers.
- **Button labels:** Verb-first: `Start Scan`, `Create Report`, `Re-run Scan`, `Clean Selected`, `Save Settings`.
- **Numbers and dates:** `tabular-nums` for all sizes, percentages, file counts, and timestamps.

## Components

Component Kit in `/workspace/components/`:
- `components/button.html`
- `components/typography.html`
- `components/card.html`
- `components/table.html`
- `components/input-field.html`
