const field = `        if editing:
          input autofocus=true aria-label="Edit"`;

// A second call keeps the component body and slot fills shared.
function editor(fields, ordered = false) {
  return `component App:
  state editing = false
  action begin:
    editing = true
    showModal("editor")${ordered ? '\n  action stop:\n    close("editor")' : ''}
  view:
    column:
      button "Begin" press=begin
      dialog id="editor" aria-label="Editor":
        button "Stop"${ordered ? ' press=stop' : ''}
${fields}
`;
}

export const editors = {
  transactional: editor(field),
  mounted: editor(field),
  ordered: editor(field, true),
  bound: editor('        input autofocus=editing aria-label="Edit"'),
  component: editor(`        Fields(active=editing)
      Fields(active=false)
component Fields(active: bool):
  view:
    column:
      if active:
        input autofocus=true aria-label="Edit"`),
  slot: editor(`        Frame():
          if editing:
            input autofocus=true aria-label="Edit"
      Frame():
        text "Empty"
component Frame:
  slot
  view:
    column:
      children`),
};

export const selectEditor = `routes nav:
  home "/" render=client
component App:
  state kind = "none"
  action pick(value: string):
    kind = value
  view:
    column navigationKey=\`\${top(nav).id}\`:
      h1 "Profile"
      select value=kind change=pick aria-label="Kind":
        option "None" value="none"
        option "Custom" value="custom"
      if kind == "custom":
        input autofocus=true aria-label="Edit"
`;

export const exitingSelect = `keyframes out:
  to opacity=0
routes nav:
  home "/" render=client
component App:
  state kind = "none"
  action begin:
    showModal("editor")
  action pick(value: string):
    kind = value
    close("editor")
  view:
    column navigationKey=\`\${top(nav).id}\`:
      h1 "Profile"
      button "Begin" press=begin
      dialog id="editor" aria-label="Editor" -exact-exit-animation="out 100ms linear both":
        select value=kind input=pick aria-label="Kind":
          option "None" value="none"
          option "Custom" value="custom"
      if kind == "custom":
        input autofocus=true aria-label="Edit"
`;

export const departingEditor = `routes nav:
  home "/":
    detail "/detail"
component App:
  state editing = false
  action next:
    nav = push(nav, "/detail")
  action begin:
    editing = true
    showModal("editor")
  view:
    main navigationKey=\`\${top(nav).id}\`:
      input submit=next blur=begin aria-label="Search"
      text top(nav).name
      dialog id="editor" aria-label="Editor":
        button "Stop" commandfor="editor" command="close"
${field}
`;

export const warning = `component App:
  view:
    column:
      button "Read" commandfor="notice" command="show-modal"
      dialog id="notice" autofocus=true aria-label="Notice":
        text "Changes take effect when you save."
        button "Dismiss" commandfor="notice" command="close"
`;

export const trace = () => {
  window.targets = [];
  document.addEventListener('beforetoggle', e => {
    window.requested = e.target.autofocus;
    window.invoker = e.source?.textContent;
  }, {capture: true, once: true});
  document.addEventListener('focusin', ({target}) => {
    if (target.closest('dialog') || target.matches('input,select'))
      targets.push(target.ariaLabel ?? target.textContent);
  });
};
