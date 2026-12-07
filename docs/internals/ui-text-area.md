# Multiline input

The public component and its view-owned TextArea state live in pkgs/uic/src/text_area.vx. The
state stores UTF-8 bytes with LF line endings. Desktop layout wraps those bytes into visible
lines with the UI font metrics. The caret and selection stay on character boundaries, and the
standard UI scroll container handles wheel input and clipping. The native font atlas still
determines which characters can be drawn.

For WebStatic and WebSsr, the component sets Element.web_text and Element.web_placeholder.
The web backend emits a native <textarea>, leaving selection, composing text, undo, and clipboard
handling to the browser. The browser sends the full edited value with the element id. Cx copies
it for the event render pass, where the matching component applies it and reports .changed().
The settle render has no edit event. DOM morphing keeps the existing textarea and only assigns
its value when it differs, preserving selection during normal typing. SSR coalesces consecutive
queued edits for the same element and preserves newer local input while a response is in flight.
