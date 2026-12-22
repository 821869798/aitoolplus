# AI ToolPlus (NSH Pure-Rust) Design System

## Target Platforms & Density
- **Primary targets**: Desktop — Windows (Win32 + Direct2D/DirectWrite), macOS (AppKit + CoreText), Linux (GTK 4 + Pango).
- **Density**: Compact desktop workbench matching the GPUI `aitoolplus-ui` layout.
  - Default window: `1180 × 760` (verified down to `960 × 640`).
  - Sidebar width: `200px` fixed; header & topbar height: `48px`; sidebar item height: `34px`.
  - Controls: `30px` (`Md`), `26px` (`Sm`), `34px` (`Lg`) buttons; `32px` text inputs; `22px` badges; `20px × 40px` switches.
  - Radii: `8px` cards/controls/dialogs (`theme().radius`), `7px` small icon/footer buttons, `6px` badges, full pill for switches.

## Semantic Color Roles
Defined centrally in `theme.json` and read strictly through `theme()` / `ui::theme::*`. No raw hex or `rgb(...)` literals in UI controls or pages.
- Surfaces: `background`, `sidebar`, `card`, `card-hover`, `popover`, `tab-bar`, `tab-active`, `table-header`.
- Borders & Inputs: `border`, `sidebar-border`, `card-border-hover`, `input`, `ring`.
- Text: `foreground`, `secondary`, `muted-foreground`.
- Accent & States: `primary`, `primary-hover`, `primary-foreground`, `accent-subtle`, `row-hover`, `row-selected`.
- Semantic Status: `success` / `success-subtle`, `warning` / `warning-subtle`, `destructive` / `danger-subtle`.
- Controls: `track-on`, `track-off`, `thumb`, `modal-backdrop`.

## Typography & Alignment Invariants
- Page title (topbar): `15.5px` bold; Brand title: `16px` bold; Section heading: `14px` semibold; Card title: `13.5px` semibold; Body/nav: `13px`; Button/control: `12.5px` medium; Badge/group header: `11px`.
- Every horizontal row, button, badge, tab, and sidebar item uses `flex_row().items_center()`, explicit height, and `flex_shrink_0()` on icons/buttons/badges.
- Every variable text node inside a flex row uses `min_w(px(0.0))` and `number_of_lines(1)` so long labels truncate instead of overflowing the viewport.

## Motion Inventory (Shell & Phase 1)
All transitions honor system reduced-motion settings automatically via NSH's native animation engine:
| Surface | State Change | Tool | Duration / Behavior |
| --- | --- | --- | --- |
| Sidebar nav items & footer buttons | Hover / active press | Native `.hover()` / `.active()` | Instant wash (`row-hover`), press opacity `0.82` |
| Buttons & icon buttons | Hover / press / disabled | Native `.hover()` / `.active()` / `.disabled_style()` | Hover tint (`primary-hover` / `card-hover`), press opacity `0.86`, disabled `0.45` |
| Segmented tabs (`ToolTab`, `SettingsTab`) | Active tab change | `nsh_base::tabs` native `indicator_style` | Smooth native sliding pill indicator |
| Switch | Checked toggle | `track_class` `transition-colors`, `thumb_class` `transition-transform` | Track cross-fade + thumb slide `translate-x-5` |
| Select popup | Open / close | `nsh_base::select` native overlay | Anchored placement under trigger |
| Modal dialogs (Provider, Prompt, Runtime, Confirm) | Open / dismiss | `nsh_base::dialog` native modal layer | Bounded centered sheet over `modal-backdrop` |
| Toast banner | Show / auto-dismiss | `when` + cancellable 3.5s timer | Transient status strip anchored bottom-right |
