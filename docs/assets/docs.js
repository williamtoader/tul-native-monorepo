(function () {
  const savedTheme = localStorage.getItem("tul-docs-theme") || "dark";
  if (savedTheme === "light") {
    document.documentElement.setAttribute("data-theme", "light");
  }

  window.toggleDocsTheme = function () {
    const isLight = document.documentElement.getAttribute("data-theme") === "light";
    const next = isLight ? "dark" : "light";
    if (next === "light") {
      document.documentElement.setAttribute("data-theme", "light");
    } else {
      document.documentElement.removeAttribute("data-theme");
    }
    localStorage.setItem("tul-docs-theme", next);
    const btn = document.getElementById("theme-toggle-btn");
    if (btn) btn.textContent = next === "light" ? "Dark Mode" : "Light Mode";
  };

  window.copyBlock = function (btn) {
    const pre = btn.parentElement && btn.parentElement.querySelector("pre");
    if (!pre) return;
    navigator.clipboard.writeText(pre.innerText).then(() => {
      const orig = btn.textContent;
      btn.textContent = "Copied!";
      setTimeout(() => {
        btn.textContent = orig;
      }, 1200);
    });
  };

  document.addEventListener("DOMContentLoaded", () => {
    const btn = document.getElementById("theme-toggle-btn");
    if (btn) {
      const isLight = document.documentElement.getAttribute("data-theme") === "light";
      btn.textContent = isLight ? "Dark Mode" : "Light Mode";
    }

    const search = document.getElementById("docs-search");
    if (search) {
      search.addEventListener("input", () => {
        const needle = search.value.trim().toLowerCase();
        const sections = document.querySelectorAll(".main section");
        sections.forEach((sec) => {
          if (!needle) {
            sec.classList.remove("hidden-by-search");
            return;
          }
          const hit = sec.innerText.toLowerCase().includes(needle);
          sec.classList.toggle("hidden-by-search", !hit);
        });
      });
    }
  });
})();

