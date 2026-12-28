// ==UserScript==
// @name         Show and reload broken images (Script Hub)
// @namespace    https://github.com/nowaytouse/script_hub
// @version      3.1.0
// @description  Press Alt+R to retry failed images without interrupting images still loading.
// @author       eight04 and Script Hub contributors
// @license      MIT
// @homepageURL  https://github.com/nowaytouse/script_hub/tree/master/integrations/userscripts
// @match        https://*/*
// @match        http://*/*
// @grant        none
// @updateURL    https://raw.githubusercontent.com/nowaytouse/script_hub/master/integrations/userscripts/reload-broken-images.user.js
// @downloadURL  https://raw.githubusercontent.com/nowaytouse/script_hub/master/integrations/userscripts/reload-broken-images.user.js
// ==/UserScript==

// Derived from eight04/show-and-reload-broken-images (MIT, Copyright 2014 eight04).
(() => {
  function retry(doc) {
    for (const img of doc.images) {
      if (!img.complete || img.naturalWidth || !/^https?:\/\//i.test(img.currentSrc || img.src)) continue;
      // Re-select the existing picture/srcset candidate; never rewrite signed URLs.
      if (img.hasAttribute("src")) img.setAttribute("src", img.getAttribute("src"));
      else if (img.hasAttribute("srcset")) img.setAttribute("srcset", img.getAttribute("srcset"));
      else {
        const source = img.closest("picture")?.querySelector("source[srcset]");
        if (source) source.setAttribute("srcset", source.getAttribute("srcset"));
      }
    }
    for (const frame of doc.querySelectorAll("iframe, frame")) {
      if (frame.contentDocument) retry(frame.contentDocument);
    }
  }

  window.addEventListener("keyup", (event) => {
    if (event.isTrusted && event.altKey && event.code === "KeyR" &&
        !event.shiftKey && !event.metaKey && !event.ctrlKey && !event.isComposing && !event.defaultPrevented)
      retry(document);
  });
})();
