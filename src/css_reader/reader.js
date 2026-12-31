// Trusted reader controls. The document consists entirely of escaped Markdown
// elements from document.rs. CSS is never parsed as HTML or evaluated as code.
(() => {
  let probe = false;
  let action = null;
  let copied = null;
  const targets = "input[data-task-index], a[data-href]";
  const activate = element => {
    if (!element) return;
    if (element.hasAttribute("data-task-index")) {
      action = { task: Number(element.dataset.taskIndex) };
    } else {
      action = { link: element.dataset.href };
    }
  };
  document.addEventListener("click", event => {
    const target = event.target.closest(targets);
    if (!target) return;
    event.preventDefault();
    activate(target);
  });
  const reduction = document.createElement("style");
  document.head.appendChild(reduction);
  window.rustidian = {
    async load(data) {
      action = copied = null;
      probe = data.probe;
      document.body.className = "is-desktop " + (data.dark ? "theme-dark" : "theme-light");
      document.getElementById("base").textContent = data.base +
        "\n:where(html){--font-text-size:" + data.size + "px}";
      document.getElementById("theme").textContent = data.css;
      reduction.textContent = data.reduce ?
        "*,*::before,*::after{animation:none!important;transition:none!important;scroll-behavior:auto!important}" : "";
      document.body.innerHTML = data.body;
      document.body.offsetHeight;
      await document.fonts.ready;
      window.scrollTo({top:data.scroll,behavior:"instant"});
      return true;
    },
    key(name, shift) {
      if (name === "Tab") {
        const list = [...document.querySelectorAll(targets + ", summary")].filter(el => el.getClientRects().length);
        const i = list.indexOf(document.activeElement);
        if (list.length) list[((i < 0 && shift ? 0 : i) + (shift ? -1 : 1) + list.length) % list.length].focus();
      } else if (name === "Enter" || name === "Space") {
        if (document.activeElement.matches("summary")) document.activeElement.click();
        else if (document.activeElement.matches(targets)) activate(document.activeElement);
        else if (name === "Space") window.scrollBy(0, innerHeight * (shift ? -0.85 : 0.85));
      } else if (name === "SelectAll") {
        window.getSelection().selectAllChildren(document.body);
      } else if (name === "Copy") {
        copied = window.getSelection().toString();
      } else {
        const delta = {ArrowUp:-42, ArrowDown:42, PageUp:-innerHeight * 0.85,
          PageDown:innerHeight * 0.85, Home:-document.body.scrollHeight, End:document.body.scrollHeight};
        if (Object.hasOwn(delta, name)) window.scrollBy(0, delta[name]);
      }
    },
    frame() {
      const result = {
        action, copied, scroll:window.scrollY, controls:{},
        animated: document.getAnimations().some(a => a.playState === "running"),
        pointer: !!document.querySelector("a[data-href]:hover, input[data-task-index]:hover")
      };
      action = copied = null;
      if (probe) {
        const box = (name, element) => {
          if (!element) return;
          const b = element.getBoundingClientRect();
          result.controls[name] = [b.left,b.top,b.right,b.bottom];
        };
        box("heading",document.querySelector("h1"));
        box("line",document.querySelector("p"));
        box("code",document.querySelector("code"));
        document.querySelectorAll(targets).forEach((el,i) => {
          if (i < 60) box("action-" + i, el);
        });
      }
      return result;
    }
  };
  return true;
})()
