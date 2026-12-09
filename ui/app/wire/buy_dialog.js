// "Contact Us to Purchase": a small dialog with the sales address and a Copy button
// (trial_welcome.html, trial_exhausted.html). Esc, Close and a click outside close it.
(function () {
  const EMAIL = "support@innoviztatechnologies.com";
  let overlay = null;
  let copyTimer = null;

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function close() {
    if (!overlay) return;
    overlay.remove();
    overlay = null;
    document.removeEventListener("keydown", onKey, true);
  }
  function onKey(e) {
    if (e.key === "Escape") { e.stopPropagation(); close(); }
  }

  window.showBuyDialog = function () {
    if (overlay) return;
    overlay = el("div", "fixed inset-0 z-50 bg-light-on-surface/35 flex items-center justify-center p-gutter-md");
    overlay.addEventListener("click", (e) => { if (e.target === overlay) close(); });
    const card = el("div", "w-full max-w-[560px] bg-light-surface border border-light-outline-variant rounded-md shadow-lg overflow-hidden flex flex-col");
    card.setAttribute("role", "dialog");
    card.setAttribute("aria-modal", "true");
    card.setAttribute("aria-labelledby", "buy-title");

    const head = el("div", "h-10 bg-light-surface-container-low border-b border-light-outline-variant px-4 flex items-center select-none");
    const title = el("span", "font-label text-label-sm text-light-on-surface", "Buy SoleCopy");
    title.id = "buy-title";
    head.appendChild(title);

    const body = el("div", "p-gutter-lg flex flex-col gap-gutter-md bg-light-surface");
    body.appendChild(el("p", "font-body text-body-md text-light-on-surface", "To buy a SoleCopy licence, email us:"));
    const row = el("div", "flex items-center justify-between gap-gutter-sm rounded border border-light-outline-variant bg-light-surface-container-low px-3 py-2");
    row.appendChild(el("span", "font-mono text-mono-sm text-light-on-surface [overflow-wrap:anywhere]", EMAIL));
    const copy = el("button", "h-8 inline-flex items-center gap-1 px-2.5 rounded border border-light-outline-variant bg-light-surface text-light-primary hover:bg-light-surface-variant font-label text-label-sm shrink-0", "Copy");
    copy.type = "button";
    copy.addEventListener("click", () => {
      try { navigator.clipboard.writeText(EMAIL).catch(() => {}); } catch (_) {}
      copy.textContent = "Copied";
      clearTimeout(copyTimer);
      copyTimer = setTimeout(() => { copy.textContent = "Copy"; }, 2000);
    });
    row.appendChild(copy);
    body.appendChild(row);

    const foot = el("div", "px-gutter-lg py-3.5 bg-light-surface-container-low border-t border-light-outline-variant flex items-center justify-end");
    const done = el("button", "h-10 px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm", "Close");
    done.type = "button";
    done.addEventListener("click", close);
    foot.appendChild(done);

    card.append(head, body, foot);
    overlay.appendChild(card);
    document.body.appendChild(overlay);
    document.addEventListener("keydown", onKey, true);
    done.focus();
  };
})();
