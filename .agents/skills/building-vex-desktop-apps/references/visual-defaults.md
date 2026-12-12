# Optional visual defaults

Use only when the user has given no UI direction and the project has no established visual language. Skip this file when a reference or existing product guides the design. These are starting points for a native productivity app.

## Organize space around the work

- Sketch the shortest path from opening the app to completing its main action. Make that work surface the largest region. A converter can fit in one form. A document browser often needs a list and detail. Add an inspector only for properties a user needs alongside the work.
- Start with a compact 44–52 logical pixel toolbar. Put identity and document context on the left, frequent commands near their target and global settings in a predictable position. Reserve a 24–28 pixel status strip for real selection, progress, validation or save information. Omit empty chrome.
- Use one continuous surface, a restrained panel color and thin separators. Start with 12–16 pixels of panel padding, 6–10 between related controls and 16–24 between groups. Use typography and alignment to convey hierarchy. Reserve cards for distinct selectable items such as theme previews.
- Give sidebars minimum useful widths and leave the main area flexible. Draw a one-pixel divider inside a wider hit region, highlight it on hover and show a resize cursor. Preserve the user's preferred width across a temporary window shrink. Collapse lower-priority panes before content becomes unreadable.
- Put each collapse control in its own pane header near the outer window edge. Keep its restore affordance at the same edge after collapse. A directional chevron and a tooltip naming the affected pane explain both state and action. Verify two hidden panes can be restored independently.

## Components and states

Use semantic theme colors for background, surface, panel, controls, border, text, muted text, accent and feedback. Keep accents for selection, focus and primary actions. Choose one icon family such as Lucide, with consistent 14–18 pixel glyphs and generous hit targets. Pair unfamiliar icons with a label. Provide hover, pressed, selected, focused and disabled states. Pair status colors with text or a recognizable symbol.

Prefer clear headings, readable body text and quiet metadata. Allow long names to truncate with a way to see the full value. Keep field labels visible while typing. Give empty states a specific explanation and an available next action when useful. Only show working commands. Preserve context during loading, offer actionable error recovery and avoid persistent success messages that obscure later state.

## Preferences when the app needs them

A handful of settings can live in a popover. For several groups, try a centered, bounded dialog around 800 by 520 logical pixels with a dim backdrop. Keep margins inside the viewport. Use a short icon-and-label category list, a scrollable content area and a fixed action footer. On narrower windows move categories to tabs, wrap preview rows and keep actions reachable. Use only categories the product needs.

- Use segmented controls for small exclusive choices, switches for independent booleans, steppers for bounded numbers and labeled fields for paths. Explain what changes and when it applies.
- For appearance, offer System, Light and Dark where supported. Render a small representative preview from the actual palette resolver, show an outline and checkmark for the selected theme, and preview changes live. Test text and focus contrast, particularly when adapting a dark-only palette for light mode.
- Pick a coherent commit model. With Save and Cancel, edit a draft, preview without writing, persist once on Save and restore the original state on Cancel or Escape. Keep the draft and show the error if saving fails. With autosave, explain it, debounce expensive work, surface failures and provide Close.
- Check keyboard navigation and focus return, backdrop input blocking, scroll clipping, resizes and reopening after a restart. Confirm the last setting and the footer remain reachable at the smallest supported window.
