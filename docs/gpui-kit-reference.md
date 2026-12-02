# GPUI Kit 0.12.0+ Architecture, Component Reference & Native Enforcement Standard

This document is the authoritative engineering specification and living reference for **GPUI Kit 0.12.0** (and future versions) within the Yomu codebase.

It serves three mandatory purposes:
1. **Mandatory Native Enforcement (Rule 3):** Establishes the non-negotiable policy that official GPUI Kit components and GPUI framework APIs must always be prioritized over custom UI implementations.
2. **Comprehensive Component & API Reference:** Provides an exhaustive catalog of all official components, modules, interfaces, and patterns available in GPUI Kit 0.12.0 (`gpui-kit = "=0.12.0"` / `vendor/gpui-component`), complete with import paths, state models, and usage examples.
3. **Custom Component Registry & Replacement Roadmap:** Tracks every single custom UI implementation currently maintained in Yomu, detailing why each exists, the specific upstream capability gap, and the exact migration trigger to replace it with an official component when upstream capabilities arrive in future releases (0.13.0+).

---

## 1. Mandatory Native Component Policy (Rule 3 Enforcement)

As defined in [AGENTS.md](file:///home/sabisho/Projects/yomu/AGENTS.md), **Rule 3** is a first-class architectural invariant:

> **Always prioritize official GPUI, GPUI Kit, and GPUI component APIs for implementing, reimplementing, improving, and refactoring application functionality.**
>
> **Never build a second UI framework or design system on top of GPUI Kit.**

### 1.1 The Native-First Decision Hierarchy

Before writing any new UI element or modifying an existing view, every engineer and AI agent must follow this decision sequence:

```text
┌─────────────────────────────────────────────────────────────┐
│ 1. Search GPUI Kit 0.12.0 Component Catalog (Section 3)    │
│    Is there an official component for this UI interaction?  │
└──────────────────────────────┬──────────────────────────────┘
                               │
               ┌───────────────┴───────────────┐
             YES                               NO
               │                               │
┌──────────────▼──────────────┐ ┌──────────────▼──────────────┐
│ 2. Inspect Official API     │ │ 4. Evaluate gpui-base /     │
│    Check constructor, traits│ │    Official GPUI Primitives │
│    Use native component     │ │    Can standard GPUI        │
│    Accept minor visual      │ │    primitives compose it?   │
│    differences if standard  │ └──────────────┬──────────────┘
└─────────────────────────────┘                │
                               ┌───────────────┴───────────────┐
                             YES                               NO
                               │                               │
┌──────────────────────────────▼┐ ┌────────────────────────────▼┐
│ 3. Compose with Native Tokens │ │ 5. Register Custom Element  │
│    Use Button, GroupBox, Tag, │ │    Requires documented gap  │
│    Icon, Kbd, etc.            │ │    Must add entry to        │
│    No custom wrapper frameworks│ │    Section 5 Registry       │
└───────────────────────────────┘ └─────────────────────────────┘
```

### 1.2 Justification Protocol for Custom UI

Custom UI implementations (e.g. manual `div()` event coordinators, custom geometry algorithms, specialized overlays) are strictly forbidden unless all three conditions are satisfied:
1. **Upstream Absence Proof:** The capability does not exist in `gpui_kit::component`, `gpui_kit::base`, or core `gpui`.
2. **Domain Invariant Necessity:** The behavior represents an uncompromisable domain requirement (such as manga dual-spread geometry, RTL panel reversal, or OS-level momentum scroll simulation on Linux/Windows where host events are missing).
3. **Registry Documentation:** The custom implementation is explicitly documented in [Section 5: Custom Component Registry](#5-yomu-custom-component-registry--upstream-replacement-roadmap) with its rationale, upstream blocker, and planned retirement criteria.

### 1.3 PR Review & Validation Checklist

Every pull request or commit touching the presentation layer (`src/ui/`, `src/app/views/`) must verify:
- [ ] No manual recreation of `Button`, `Input`, `Switch`, `Checkbox`, `Dialog`, `Sidebar`, `Kbd`, `Tag`, `Spinner`, or `Table`.
- [ ] No hardcoded theme colors or custom palette definitions; semantic tokens (`cx.theme()` / `UiColors`) are used exclusively.
- [ ] Stateless views implement `RenderOnce` or return standard builders; stateful views retain `Entity<T>` state handles outside render loops.
- [ ] If a custom layout or controller was created or modified, its entry in [Section 5](#5-yomu-custom-component-registry--upstream-replacement-roadmap) has been created or updated.

---

## 2. Framework Architecture & Layering Model

GPUI Kit organizes desktop user interfaces into distinct, unidirectional layers:

```text
┌──────────────────────────────────────────────────────────────────┐
│  Tier 3: Application Orchestration (src/app/, src/main.rs)       │
│  Window lifecycle, view routing, async workers, persistence      │
└─────────────────────────────────┬────────────────────────────────┘
                                  │
┌─────────────────────────────────▼────────────────────────────────┐
│  Tier 2: UI Presentation Layer (src/ui/)                         │
│  Screens, toolbars, overlays, domain-adapted presentation views  │
└─────────────────────────────────┬────────────────────────────────┘
                                  │
┌─────────────────────────────────▼────────────────────────────────┐
│  gpui-kit = "=0.12.0" Umbrella Crate                             │
├────────────────────────────────┬─────────────────────────────────┤
│  gpui_kit::component           │  Themed, styled UI components   │
│  (vendor/gpui-component)       │  (Button, Dialog, Input, etc.)  │
├────────────────────────────────┼─────────────────────────────────┤
│  gpui_kit::base                │  Unstyled behavior & layout     │
│  (gpui-base = "=0.12.0")       │  (animation, geometry, focus)   │
├────────────────────────────────┼─────────────────────────────────┤
│  gpui_kit::assets              │  Embedded vector icon assets    │
│  (gpui-kit-assets = "=0.12.0") │  (Lucide icon suite)            │
├────────────────────────────────┼─────────────────────────────────┤
│  gpui / gpui-fast              │  Core GPUI platform & engine    │
│  (gpui-fast = "=0.1.20")       │  (Vello/WGPU, event loop, text) │
└────────────────────────────────┴─────────────────────────────────┘
```

### 2.1 Component State Models

GPUI Kit 0.12.0 components fall into two architectural categories:

| Category | Trait / Type | Characteristics | Examples |
| :--- | :--- | :--- | :--- |
| **Stateless** | `RenderOnce` / `IntoElement` | Constructed per-frame in `render()`. Holds no long-lived entity handle. Mutates application model via event callbacks (`on_click`, `on_change`). | `Button`, `Badge`, `Tag`, `Kbd`, `Switch`, `Checkbox`, `Alert`, `Spinner`, `GroupBox`, `Separator` |
| **Stateful** | `Entity<State>` | View retains an `Entity<T>` handle created during initialization (`cx.new(...)`). The component builder accepts `&self.state` in `render()`. Emits typed events (`cx.subscribe(...)`). | `InputState`, `TextareaState`, `SelectState`, `ListState`, `TableState`, `DiffState`, `CommandState`, `TreeState` |

### 2.2 Event Conventions

- **Commands (`Button`, `DropdownButton`, `Link`):** Use `on_click(move |event, window, cx| { ... })`. Represents an imperative action.
- **Value Requests (`Switch`, `Checkbox`, `Radio`, `RadioGroup`):** Use `on_change(move |&value, window, cx| { ... })`. The callback receives a borrowed reference to the newly requested value and notifies the owner; it does not directly mutate internal model state.
- **Retained Streams (`Input`, `Select`, `List`):** Retain event subscriptions using `cx.subscribe(&self.state, move |this, state, event, cx| { ... })`.

---

## 3. GPUI Kit 0.12.0 Component Catalog

This section documents all official components available in GPUI Kit 0.12.0 (`vendor/gpui-component/src/`). All imports are relative to `gpui_kit::component::`.

### 3.1 Form & Input Controls

#### `Input` / `InputState`
- **Module:** `gpui_kit::component::input::{Input, InputState, InputEvent}`
- **State Model:** Stateful (`Entity<InputState>`).
- **Description:** Single-line text input supporting placeholders, clear buttons, passwords, masks, prefix/suffix icons, and validation states.
- **Key Methods:**
  - `InputState::new(window, cx).placeholder("Search...")`
  - `Input::new(&self.input).size(Size::Small).cleanable()`
- **Example:**
  ```rust
  let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter series..."));
  // In render:
  Input::new(&self.input).cleanable()
  ```

#### `Textarea` / `TextareaState`
- **Module:** `gpui_kit::component::input::{Textarea, TextareaState}`
- **State Model:** Stateful (`Entity<TextareaState>`).
- **Description:** Multi-line text area supporting line numbers, scroll sync, and auto-growing heights.

#### `Editor` / `EditorState`
- **Module:** `gpui_kit::component::input::{Editor, EditorState}`
- **State Model:** Stateful (`Entity<EditorState>`).
- **Description:** Full-featured code editor with Tree-sitter syntax highlighting, cursor navigation, and code selection.

#### `NumberInput`
- **Module:** `gpui_kit::component::input::{NumberInput, NumberInputEvent}`
- **State Model:** Stateful.
- **Description:** Numeric input with step buttons, keyboard arrow modulation, min/max clamping, and decimal precision.

#### `OtpInput`
- **Module:** `gpui_kit::component::input::{OtpInput, OtpInputState}`
- **State Model:** Stateful.
- **Description:** Segmented one-time password / PIN code input boxes with auto-focus advance.

#### `Select` / `SelectState`
- **Module:** `gpui_kit::component::select::{Select, SelectState, SelectDelegate, SelectItem}`
- **State Model:** Stateful (`Entity<SelectState<D>>` where `D: SearchableListDelegate`).
- **Description:** Dropdown selection picker with keyboard search, highlighting, and custom item rendering.
- **Note:** Requires a stateful delegate. For lightweight enum selection in pure-props views, see `Button::dropdown_menu_with_anchor`.

#### `Combobox` / `ComboboxState`
- **Module:** `gpui_kit::component::combobox::{Combobox, ComboboxState}`
- **State Model:** Stateful (`Entity<ComboboxState<D>>`).
- **Description:** Editable text input combined with an autocomplete dropdown list.

#### `Checkbox`
- **Module:** `gpui_kit::component::checkbox::Checkbox`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Two-state or indeterminate checkbox with label.
- **Key Methods:** `.checked(bool)`, `.label("Label")`, `.disabled(bool)`, `.on_change(...)`
- **Example:**
  ```rust
  Checkbox::new("remember")
      .checked(self.remember)
      .label("Remember layout")
      .on_change(cx.listener(|this, next, _, cx| {
          this.remember = *next;
          cx.notify();
      }))
  ```

#### `Switch`
- **Module:** `gpui_kit::component::switch::Switch`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Toggle switch control for binary settings.
- **Key Methods:** `.checked(bool)`, `.disabled(bool)`, `.on_change(...)`
- **Example:**
  ```rust
  Switch::new("vim-mode")
      .checked(self.settings.vim_mode)
      .on_change(cx.listener(|this, val, _, cx| {
          this.settings.vim_mode = *val;
          cx.notify();
      }))
  ```

#### `Radio` / `RadioGroup`
- **Module:** `gpui_kit::component::radio::{Radio, RadioGroup}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Mutually exclusive option selection. `RadioGroup` provides keyboard arrow navigation across child radios.
- **Key Methods:** `RadioGroup::new("theme").selected_index(Some(idx)).child(Radio::new("dark")).on_change(...)`

#### `Slider` / `SliderState`
- **Module:** `gpui_kit::component::slider::{Slider, SliderState}`
- **State Model:** Stateful (`Entity<SliderState>`).
- **Description:** Continuous or stepped horizontal range slider with tooltip bubble.

#### `Toggle` / `ToggleGroup`
- **Module:** `gpui_kit::component::button::{Toggle, ToggleGroup, ToggleVariants}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Segmented action toggle button or button strip. Supports `.segmented()` and `.single()` modes.

#### `Rating`
- **Module:** `gpui_kit::component::rating::Rating`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Star rating indicator and selector with half-star support.

#### `Stepper`
- **Module:** `gpui_kit::component::stepper::Stepper`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Horizontal multi-step progress indicator for onboarding or multi-phase workflows.

#### `ColorPicker` / `ColorPickerState`
- **Module:** `gpui_kit::component::color_picker::{ColorPicker, ColorPickerState}`
- **State Model:** Stateful.
- **Description:** Visual color picker popover with Hue/Saturation/Lightness canvas and HEX/RGBA input.

#### `DatePicker` / `DatePickerState`
- **Module:** `gpui_kit::component::time::{DatePicker, DatePickerState, calendar::Calendar}`
- **State Model:** Stateful.
- **Description:** Dropdown date picker with calendar grid and locale awareness.

#### `TimeField` / `TimeFieldState`
- **Module:** `gpui_kit::component::time::{TimeField, TimeFieldState}`
- **State Model:** Stateful.
- **Description:** 12-hour or 24-hour time selector with hour/minute/second segments.

#### `Form` / `Field`
- **Module:** `gpui_kit::component::form::{v_form, h_form, field, Field}`
- **State Model:** Stateless layout container.
- **Description:** Responsive grid layout for form controls. Manages label alignment (`Axis::Horizontal` / `Axis::Vertical`), column counts, field spans, and trailing action footers.
- **Example:**
  ```rust
  v_form()
      .columns(2)
      .child(field().label("Title").child(Input::new(&self.title)))
      .child(field().label("Volume").child(Input::new(&self.volume)))
  ```

---

### 3.2 Display, Indicators & Feedback

#### `Button` / `ButtonGroup`
- **Module:** `gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants, ButtonRounded}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Primary clickable UI button supporting semantic variants, custom corner radii, icons, loading spinners, tooltips, and accessibility labels.
- **Key Methods:**
  - Variants: `.primary()`, `.secondary()`, `.ghost()`, `.danger()`, `.outline()`
  - Sizing: `.size(Pixels)`, `.compact()`, `.xsmall()`, `.small()`, `.large()`
  - Content: `.label("Save")`, `.icon(IconName::Save)`, `.loading(bool)`
  - Tooltips: `.tooltip("Shortcut: ⌘S")`, `.tooltip_placement(Placement::Top)`
  - Popups: `.dropdown_menu(move |menu, window, cx| { ... })`
- **Example:**
  ```rust
  Button::new("import-btn")
      .primary()
      .icon(IconName::FolderPlus)
      .label("Import Books")
      .on_click(cx.listener(|this, _, window, cx| this.open_import(window, cx)))
  ```

#### `Icon`
- **Module:** `gpui_kit::component::Icon`, `gpui_kit::assets::IconName`
- **State Model:** Stateless (`IntoElement`).
- **Description:** High-performance vector Lucide icon with semantic sizing and coloring.
- **Key Methods:** `Icon::new(IconName::Search).size(px(16.)).color(colors.muted)`

#### `Badge` / `Tag`
- **Module:** `gpui_kit::component::badge::Badge`, `gpui_kit::component::tag::Tag`
- **State Model:** Stateless (`RenderOnce`).
- **Description:**
  - `Badge`: Compact circular or rounded status/count badge.
  - `Tag`: Dismissible or selectable chip with border, rounded radius, and label.
- **Example:**
  ```rust
  Tag::primary().small().child("Completed")
  Tag::secondary().child("Action").on_close(|_, _, _| {})
  ```

#### `Avatar`
- **Module:** `gpui_kit::component::avatar::{Avatar, AvatarGroup}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Circular or rounded user avatar supporting image URLs with fallback text initials and presence status dots.

#### `Label`
- **Module:** `gpui_kit::component::label::Label`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Typography primitive with semantic size tiers (`.text_xs()`, `.text_sm()`, `.text_md()`, `.text_lg()`), font weights (`FontWeight::SEMIBOLD`), and theme color integration.

#### `Kbd`
- **Module:** `gpui_kit::component::kbd::Kbd`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Native desktop keyboard shortcut cap element formatted according to host OS conventions. Accepts a single `gpui::Keystroke` via `Kbd::new(stroke)` or an arbitrary compound/range label (`"Esc"`, `"gg / G"`, `"j, k, h, l / Arrows"`) via `Kbd::label(label)` (added in `0.12.0`).

#### `LiveRegion`
- **Module:** `gpui_kit::component::live_region::LiveRegion`
- **State Model:** Stateless (`Element`).
- **Description:** AccessKit live-region element (`0.12.0`) that announces text changes politely (or assertively via `.assertive()`) to assistive technology without moving focus. Can be visually hidden via `.absolute().size_0().overflow_hidden()`.

#### `Alert`
- **Module:** `gpui_kit::component::alert::{Alert, AlertVariant}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Prominent feedback callout box.
- **Variants:** `.info()`, `.success()`, `.warning()`, `.error()`
- **Key Methods:** `.title("Warning")`, `.description("File could not be found.")`, `.icon(IconName::AlertTriangle)`

#### `Spinner`
- **Module:** `gpui_kit::component::spinner::Spinner`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Hardware-accelerated smooth SVG rotating spinner for loading and decoding states.
- **Key Methods:** `Spinner::new().size(px(16.))`

#### `Skeleton`
- **Module:** `gpui_kit::component::skeleton::Skeleton`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Animated pulsing placeholder shape displayed while media or metadata loads.

#### `ShimmerText`
- **Module:** `gpui_kit::component::shimmer::{ShimmerText, ShimmerStyle}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Shimmer gradient animation running across streaming or updating text lines.

#### `Marker`
- **Module:** `gpui_kit::component::marker::{Marker, MarkerVariant}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Inline status dot indicator (e.g. online, error, unread).

#### `Progress` / `ProgressCircle`
- **Module:** `gpui_kit::component::progress::{Progress, ProgressCircle}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Linear horizontal progress bar or circular ring indicator representing completion percentages (0.0 to 1.0).
- **Example:**
  ```rust
  Progress::new().value(current_page as f32 / total_pages as f32)
  ```

#### `Tooltip` / `HoverCard`
- **Module:** `gpui_kit::component::tooltip::Tooltip`, `gpui_kit::component::hover_card::{HoverCard, HoverCardState}`
- **State Model:** Tooltip is stateless via `.tooltip(...)`; HoverCard is stateful (`Entity<HoverCardState>`).
- **Description:** Floating informative labels or rich preview cards appearing after a pointer hover delay.

#### `Clipboard`
- **Module:** `gpui_kit::component::clipboard::Clipboard`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** One-click copy button that places text into system clipboard and flips to a checkmark confirmation.

#### `TextView`
- **Module:** `gpui_kit::component::text::TextView`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Formatted text renderer supporting Markdown parsing (`TextView::markdown(id, text)`) and raw HTML.

#### `Link`
- **Module:** `gpui_kit::component::link::Link`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Clickable hyperlink text with hover underline and keyboard focus.

#### `Empty`
- **Module:** `gpui_kit::component::empty::{Empty, EmptyHeader, EmptyTitle, EmptyDescription, EmptyMedia, EmptyAction}`
- **State Model:** Stateless composite layout.
- **Description:** Standardized placeholder view for empty collections, missing search results, or zero-state views.
- **Example:**
  ```rust
  Empty::new()
      .media(EmptyMedia::icon(IconName::BookOpen))
      .title("No books in library")
      .description("Import folders or archives to start reading.")
      .action(Button::new("add").primary().label("Import Manga"))
  ```

#### `Separator`
- **Module:** `gpui_kit::component::separator::Separator`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Subtle 1px divider rule supporting horizontal and vertical orientations.

---

### 3.3 Overlays, Popups & Dialogs

#### `Dialog` / `WindowExt::open_dialog`
- **Module:** `gpui_kit::component::dialog::{Dialog, DialogHeader, DialogTitle, DialogDescription, DialogFooter}`, `gpui_kit::component::WindowExt`
- **State Model:** Asynchronous window-level overlay managed via `WindowExt`.
- **Description:** Modal dialog centered in the window with backdrop occlusion and focus trapping.
- **Key Methods:**
  - `window.open_dialog(cx, move |dialog, window, cx| { ... })`
  - `window.close_dialog(cx)`
- **Example:**
  ```rust
  window.open_dialog(cx, |dialog, _, _| {
      dialog
          .title("Import Folder")
          .description("Select a directory containing manga archives or images.")
          .footer(|_, _| Button::new("ok").primary().label("Choose"))
  });
  ```

#### `AlertDialog` / `WindowExt::open_alert_dialog`
- **Module:** `gpui_kit::component::dialog::AlertDialog`, `gpui_kit::component::WindowExt`
- **State Model:** Window-level overlay.
- **Description:** Opinionated confirmation alert with danger/warning icons and confirm/cancel buttons.
- **Example:**
  ```rust
  window.open_alert_dialog(cx, |alert, _, _| {
      alert
          .warning()
          .title("Remove Book?")
          .description("This removes the book from your library. The original file will not be deleted.")
          .show_cancel(true)
  });
  ```

#### `Sheet` / `WindowExt::open_sheet`
- **Module:** `gpui_kit::component::sheet::Sheet`, `gpui_kit::component::WindowExt`
- **State Model:** Window-level slide-over overlay.
- **Description:** Drawer panel sliding in from window edges (`Placement::Left`, `Placement::Right`, `Placement::Bottom`).

#### `Notification` / `WindowExt::push_notification`
- **Module:** `gpui_kit::component::notification::{Notification, NotificationType}`, `gpui_kit::component::WindowExt`
- **State Model:** Window-level stacked toast system.
- **Description:** Floating desktop notifications with auto-dismiss durations, titles, icons, and action buttons.
- **Example:**
  ```rust
  window.push_notification(
      Notification::info("Library Reindexed").autohide(Duration::from_secs(3)),
      cx,
  );
  ```

#### `Popover`
- **Module:** `gpui_kit::component::popover::{Popover, PopoverTrigger, PopoverContent}`
- **State Model:** Floating anchored overlay.
- **Description:** Contextual popup card attached to an anchor element.

#### `PopupMenu` / `DropdownMenu` / `ContextMenuExt`
- **Module:** `gpui_kit::component::menu::{PopupMenu, DropdownMenu, PopupMenuItem, ContextMenuExt}`
- **State Model:** Context menu layer.
- **Description:** Right-click context menus and button dropdown menus supporting icons, shortcuts, separators, and sub-menus.
- **Example:**
  ```rust
  row.context_menu(move |menu, window, cx| {
      menu.item(PopupMenuItem::new("open").label("Read Book").icon(IconName::BookOpen))
          .separator()
          .item(PopupMenuItem::new("delete").danger().label("Remove"))
  })
  ```

#### `Command` / `CommandPalette`
- **Module:** `gpui_kit::component::command::{Command, CommandState, CommandGroup, CommandItem}`
- **State Model:** Stateful (`Entity<CommandState>`).
- **Description:** Spotlight / Raycast style searchable keyboard command palette.

#### `FocusTrapElement`
- **Module:** `gpui_kit::component::FocusTrapElement`
- **State Model:** Container wrapper element.
- **Description:** Confines Tab / Shift+Tab keyboard focus navigation strictly within a container subtree (used internally by `Dialog` and `Sheet`).

---

### 3.4 Navigation & Layout Structures

#### `Tabs` / `TabBar`
- **Module:** `gpui_kit::component::tab::{Tab, TabBar}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Horizontal segmented tab bar with active indicator bar and badge counts.

#### `Sidebar`
- **Module:** `gpui_kit::component::sidebar::{Sidebar, SidebarMenu, SidebarMenuItem, SidebarGroup, SidebarHeader, SidebarFooter}`
- **State Model:** Stateless or stateful panel layout.
- **Description:** macOS HIG desktop navigation sidebar supporting grouped navigation items, icons, active selection pills, and badge counts.
- **Example:**
  ```rust
  Sidebar::new("app-sidebar")
      .header(SidebarHeader::new().child(TitleBar::new()))
      .child(
          SidebarMenu::new()
              .child(SidebarMenuItem::new("library").label("Library").icon(IconName::Library).active(true))
              .child(SidebarMenuItem::new("history").label("Continue Reading").icon(IconName::Clock))
      )
  ```

#### `TitleBar` / `StatusBar`
- **Module:** `gpui_kit::component::TitleBar`, `gpui_kit::component::status_bar::StatusBar`
- **State Model:** Stateless (`RenderOnce`).
- **Description:**
  - `TitleBar`: Integrated window title bar with drag regions and window controls.
  - `StatusBar`: Bottom window status bar for zoom percentages, page counters, and background task indicators.

#### `Breadcrumb`
- **Module:** `gpui_kit::component::breadcrumb::{Breadcrumb, BreadcrumbItem, BreadcrumbSeparator}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Hierarchical navigation trail for folder or series deep navigation.

#### `Pagination`
- **Module:** `gpui_kit::component::pagination::Pagination`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Page number jumper with previous/next arrows and compact ellipsis view.

#### `Accordion` / `Collapsible`
- **Module:** `gpui_kit::component::accordion::{Accordion, AccordionItem}`, `gpui_kit::component::collapsible::Collapsible`
- **State Model:** Stateless or stateful collapsible containers.
- **Description:** Animated expandable disclosure sections.

#### `GroupBox`
- **Module:** `gpui_kit::component::group_box::{GroupBox, GroupBoxVariants}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Labeled container card with rounded borders and optional sub-headers. Standard container for desktop preferences rows.
- **Example:**
  ```rust
  GroupBox::new()
      .title("Reading Direction")
      .child(Switch::new("rtl").label("Right-to-Left (Manga)"))
  ```

#### `Resizable` (`h_resizable`, `v_resizable`)
- **Module:** `gpui_kit::component::resizable::{h_resizable, v_resizable, resizable_panel, ResizableState, resize_handle}`
- **State Model:** Stateful (`Entity<ResizableState>`).
- **Description:** Draggable split panes with min/max bounds and collapse-to-edge support.

#### `Dock`
- **Module:** `gpui_kit::component::dock::{Dock, DockArea, DockItem}`
- **State Model:** Stateful window docking manager.
- **Description:** Multi-tab dockable IDE panel layout with detachable tabs and split tiles.

#### `Scrollbar` / `ScrollableElement`
- **Module:** `gpui_kit::component::scroll::{Scrollbar, ScrollableElement, ScrollbarHandle}`
- **State Model:** Stateless element wrapper or stateful handle.
- **Description:** High-performance desktop scroll container with overlay track and thumb.

#### `WindowBorder`
- **Module:** `gpui_kit::component::window_border::{WindowBorder, window_border}`
- **State Model:** Window-level decoration.
- **Description:** Platform window border with customizable corner radii and shadow effects.

---

### 3.5 Data Display & Collections

#### `DataTable`
- **Module:** `gpui_kit::component::table::{DataTable, TableState, TableDelegate}`
- **State Model:** Stateful (`Entity<TableState<D>>` where `D: TableDelegate`).
- **Description:** Full-featured virtualized data table supporting column resizing, sorting, row selection, sticky headers, and custom cell delegates.

#### `Table` (Declarative)
- **Module:** `gpui_kit::component::table::{Table, TableHeader, TableHead, TableBody, TableRow, TableCell}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Lightweight HTML-style declarative table for static data, keybinding cheat-sheets, and properties lists.

#### `VirtualList`
- **Module:** `gpui_kit::component::virtual_list::{v_virtual_list, h_virtual_list, VirtualList, VirtualListScrollHandle}`
- **State Model:** Viewport-culled virtualized list.
- **Description:** High-performance $O(1)$ renderer for massive collections (thousands of items) that only instantiates elements currently visible in the scroll viewport.
- **Example:**
  ```rust
  v_virtual_list(
      "library-list",
      total_items,
      &self.scroll_handle,
      move |visible_range, _window, cx| {
          visible_range.map(|idx| render_row(idx, cx)).collect()
      },
  )
  ```

#### `List`
- **Module:** `gpui_kit::component::list::{List, ListState, ListDelegate, ListItem}`
- **State Model:** Stateful (`Entity<ListState<D>>`).
- **Description:** Searchable list container with built-in selection tracking and filtering.

#### `Tree`
- **Module:** `gpui_kit::component::tree::{Tree, TreeState, TreeItem, TreeEntry}`
- **State Model:** Stateful (`Entity<TreeState>`).
- **Description:** Hierarchical tree view for file explorers, outline sidebars, and nested series volumes.

#### `DescriptionList`
- **Module:** `gpui_kit::component::description_list::{DescriptionList, DescriptionItem}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Key-value metadata table for comic information, archive attributes, and file properties.

#### `Settings`
- **Module:** `gpui_kit::component::setting::{Settings, SettingPage, SettingGroup, SettingItem, SettingField}`
- **State Model:** Structured settings framework.
- **Description:** Complete settings window builder with sidebar navigation, search filtering, and field groups.

#### `Diff`
- **Module:** `gpui_kit::component::diff::{Diff, DiffState, DiffFile}`
- **State Model:** Stateful (`Entity<DiffState>`).
- **Description:** Read-only unified or side-by-side Git diff viewer with syntax highlighting and hunk expansion.

---

### 3.6 Media, Chat & Messaging

#### `Message` / `Bubble` / `Attachment`
- **Module:** `gpui_kit::component::message::{Message, MessageContent, MessageAlignment}`, `gpui_kit::component::bubble::Bubble`, `gpui_kit::component::attachment::Attachment`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** Chat and messaging elements with speech bubbles, sender alignment (incoming/outgoing), and media attachments.

#### `MessageScroller`
- **Module:** `gpui_kit::component::message_scroller::{MessageScroller, MessageScrollerState}`
- **State Model:** Stateful (`Entity<MessageScrollerState>`).
- **Description:** Pinned auto-scrolling message list with bottom-lock detection.

---

### 3.7 Charts & Data Visualization

#### `Chart` / `Plot`
- **Module:** `gpui_kit::component::chart::{AreaChart, BarChart, LineChart, PieChart, RadarChart}`, `gpui_kit::component::plot::{Plot, IntoPlot}`
- **State Model:** Stateless (`RenderOnce`).
- **Description:** High-performance GPU-rendered charts (bar, line, area, pie, radar) with interactive hover tooltips and legends.

---

## 4. Core Framework APIs & Platform Services

In addition to visual components, GPUI Kit provides core platform runtime facilities:

### 4.1 Actions, Keybindings & Focus Dispatch
- **`gpui::actions!`:** Declares typed action structs (e.g. `actions!(yomu, [NextPage, PrevPage, ToggleVim])`).
- **`cx.bind_keys([KeyBinding::new("right", NextPage, None)])`:** Registers hotkeys with keyboard context filtering.
- **`div().on_action(cx.listener(|this, &NextPage, window, cx| { ... }))`:** Attaches action dispatch listeners to elements.
- **`FocusHandle`:** Managed via `cx.focus_handle()`. Attached using `div().track_focus(&self.focus_handle)`. Provides Tab ordering and key event routing.

### 4.2 Asynchronous Tasks & Executor Scheduling
- **`cx.spawn(move |mut this, mut cx| async move { ... })`:** Spawns async UI tasks bound to entity lifecycles. Automatically cancelled on entity drop.
- **`cx.background_executor().spawn(async move { ... })`:** Off-UI thread executor pool for CPU-intensive work (archive parsing, image decompression, SIMD scaling). Never perform file I/O or decompression on the UI thread.

### 4.3 Animation & Hardware Transitions
- **`gpui_kit::base::animation::EffectTransition`:** Smooth CSS-like transitions (`.fade(0.0, 1.0)`, `.slide_y(px(-6.), px(0.))`, `.ease(ease_out_cubic)`).
- **Permanent Motion Policy:** Yomu enforces `cx.set_reduce_motion(false)`. High-frequency surfaces (comic canvas, list rows) remain static to maximize throughput; navigation orientation uses 120–140 ms transitions.

### 4.4 Theming & Color Tokens
- **`ActiveTheme` / `cx.theme()`:** Accesses active `ColorTokens` (background, foreground, primary, border, muted, accent).
- **Semantic Mapping (`UiColors`):** Gruvbox palette is mapped through `UiColors` into GPUI Kit theme tokens, guaranteeing consistent dark/light mode switches.

---

## 5. Yomu Custom Component Registry & Upstream Replacement Roadmap

This registry tracks every custom UI implementation in Yomu. When upstream GPUI Kit releases introduce capabilities that resolve the identified blocker, the custom code must be refactored and retired.

| # | Component / File | Purpose & Responsibility | Why Custom (Technical Blocker) | Upstream Capability Gap | Target Official Component | Migration Trigger & Criteria | Status |
| :-: | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **1** | **`PlatformScrollController`**<br>`src/ui/scroll.rs` | Kinetic momentum glide tracking for Linux & Windows. | GPUI synthesizes inertial trackpad events only on macOS via AppKit window server. On Linux/Windows, raw physical deltas stop immediately when fingers lift. | Native trackpad inertia synthesis in GPUI platform backends (`gpui-fast-linux`, `gpui-fast-windows`). | GPUI native `overflow_y_scroll()` and `ScrollHandle`. | When GPUI native momentum is available on Linux Wayland/X11, remove `PlatformScrollController` and use pure `ScrollHandle`. | **Active** (Documented upstream tracking) |
| **2** | **Reader Canvas & Dual Spread Geometry**<br>`src/ui/reader.rs`<br>`src/ui/reader_state.rs` | Dual-page spread pairing, aspect ratio threshold calculations, RTL reading direction reversal, and dynamic texture caching. | Domain-specific manga viewing algorithms. Generic UI toolkits do not provide manga spread pairing, RTL page geometry, or SIMD texture caching limits. | Domain invariant; manga reader logic is not a standard desktop widget. | Retain domain algorithms; continue migrating controls (bars, indicators) to native components. | Retain domain geometry engine. | **Permanent Custom** (Core domain logic) |
| **3** | **Reader Lateral Turners & Hover Zones**<br>`src/ui/reader.rs` | Invisible pointer-hover hitboxes at window edges that fade in lateral turn arrows and floating header. | Edge-to-edge media reader pattern requiring proximity-based autohide overlays. | No native "autohide proximity overlay" component in GPUI Kit. | Composed of native `Button` and `Icon` primitives inside custom edge layout. | Replace wrapper layout if GPUI Kit introduces an official `OverlayZone` or `HoverEdge` container. | **Active** (Composed of native controls) |
| **4** | **Help Overlay Shortcut Badges**<br>`src/ui/overlays.rs` | In-reader keyboard help cheat-sheet rendered via `window.open_dialog`. | Shortcut badge gap (`Kbd::label`) resolved in `0.12.0` (`overlays.rs` and `settings_view.rs` migrated from `Tag` to `Kbd::label`). | None for shortcut badges; `Dialog` focus return on reader close remains verified via `Overlay` key-routing mirror. | Native `Dialog` + `Kbd::label`. | Completed `Kbd::label` migration in `0.12.0`. | **Migrated** (`Kbd::label` adopted) |
| **5** | **Settings View Shell**<br>`src/ui/settings_view.rs` | macOS HIG preferences view using native `Sidebar`, `TabBar`, `GroupBox`, `Separator`, `Switch`, `ToggleGroup`, `Slider`, `Select`, `DescriptionList`, `Table`, `Kbd::label`, and `DropdownMenu`. | 1. Official `gpui_kit::component::setting::Settings` always renders a side-by-side `h_resizable` sidebar and cannot collapse to a compact `TabBar` below `720px`.<br>2. Its `SettingField` API expects `&App` closures rather than Yomu's pure-props `SettingsViewProps`, and its sidebar search input captures `Escape` / focus. | Compact/narrow-window `TabBar` collapse support and props-driven `Settings` shell. | Native `Settings` (`gpui_kit::component::setting`). | Re-evaluate outer shell if GPUI Kit `Settings` adds narrow-window `TabBar` collapse; inner controls (`Select`, `Slider`, `ToggleGroup`, `DescriptionList`, `Kbd::label`) are already migrated. | **Partial / Active** (All inner controls native; outer shell kept for responsive compact `TabBar`) |
| **6** | **Responsive Card Grid Geometry**<br>`src/ui/components.rs`<br>`src/ui/library_view.rs` | `compute_responsive_grid_scaled` calculating card width, height, columns, and gaps based on container width and pinch scale. | GPUI Kit layout primitives are flexbox (`h_flex`, `v_flex`) or fixed `grid_layout`. It lacks auto-filling responsive grid containers with fixed aspect ratio items. | Responsive auto-fill grid container (equivalent to CSS `grid-template-columns: repeat(auto-fill, minmax(...))`). | Official `Grid` / `AutoGrid` layout component. | When GPUI Kit provides an auto-wrapping responsive grid container with aspect-ratio constraints. | **Active** |
| **7** | **Two-Pane Desktop Shell Router**<br>`src/app/views/shell.rs` | Application shell managing the 240px persistent collapsible sidebar, 52px top toolbar, content switcher, and edge-to-edge Reader mode. | Application-level top-level view orchestrator tailored to Yomu's view states (Library, Continue Reading, Details, Settings, Reader). | None (Shell orchestration is application responsibility). | Composed of native `Sidebar`, `SidebarMenu`, `TitleBar`, and `Toolbar`. | Retain shell orchestration. | **Permanent Custom** (Application Shell) |
| **8** | **Modal Dialog Routing Scrim**<br>`src/ui/overlays.rs` | `Overlay::Confirm` and `Overlay::Series` dialogs rendered as centered scrim overlays in `Yomu::render`. | Allows unified overlay routing with synchronous rendering from application state without secondary window handle mutations. | Synchronous dialog layer integration matching Yomu single-window architecture. | Native `WindowExt::open_dialog` / `open_alert_dialog`. | Evaluate migrating confirmation dialogs directly to `window.open_alert_dialog` when dialog dispatch cleanly integrates with headless UI tests. | **Active** |

---

## 6. Post-0.12.0 Upgrade & Maintenance Protocol

This document is a **living specification**. Whenever GPUI Kit dependencies are upgraded beyond 0.12.0 (e.g. 0.13.0, 1.0.0), engineers and agents must execute the following maintenance protocol:

### Step 1: Inspect Upstream Changes
Run a diff of upstream exports between the current and new version:
```bash
# Compare exports in vendor/gpui-component/src/lib.rs or inspect git diff
git diff <old-tag>..<new-tag> -- vendor/gpui-component/src/lib.rs
```

### Step 2: Update the Component Catalog (Section 3)
- Add newly introduced components to their respective categories in [Section 3](#3-gpui-kit-0110-component-catalog).
- Update modified component constructors, traits, or state requirements.
- Note any deprecated components.

### Step 3: Reconcile the Custom Component Registry (Section 5)
- For every entry in [Section 5](#5-yomu-custom-component-registry--upstream-replacement-roadmap):
  1. Check if the newly released GPUI Kit version resolves the upstream gap.
  2. If resolved, implement the native replacement.
  3. Validate using the full test matrix (`devenv shell cargo test --all-targets`).
  4. Update the registry entry's status to **Migrated** (or remove/archive it).

### Step 4: Record Version History
Append an entry to the Version Changelog table below.

---

## 7. Version Changelog

| Date | GPUI Kit Version | Action | Key Additions / Migrations |
| :--- | :--- | :--- | :--- |
| **2026-11-29** | `0.11.0` (`gpui-fast 0.1.19`) | Initial Document Creation | Comprehensive catalog of all 0.11.0 components; Rule 3 enforcement policy; complete registry of 8 custom Yomu UI elements and retirement roadmaps. |
| **2026-12-02** | `0.12.0` (`gpui-fast 0.1.20`) | Upgrade & Native Migration | Upgraded to `gpui-kit 0.12.0` (`gpui-fast 0.1.20`, `gpui-pre 0.3.15`); added `Kbd::label` and `LiveRegion` to catalog; migrated Help/Settings shortcut badges to `Kbd::label`, destructive menu items to `PopupMenuItem::danger()`, reader/library search announcements to `LiveRegion`, toolbar toggles and Settings enums to segmented `ToggleGroup`, About metadata to `DescriptionList`, spread ratio to `Slider`, and color scheme picker to searchable `Select`. |
