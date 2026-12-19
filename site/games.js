(() => {
  const STATUS = {
    tested: ["Tested", "status-tested"],
    preset: ["macOS Preset", "status-preset"],
    native: ["Native Mac", "status-native"],
    db: ["In DB", "status-db"],
    anticheat: ["Anti-Cheat", "status-ac"],
  };

  function esc(text) {
    return String(text).replace(/[&<>"']/g, (ch) => ({
      "&": "&amp;",
      "<": "&lt;",
      ">": "&gt;",
      '"': "&quot;",
      "'": "&#39;",
    }[ch]));
  }

  function renderRow(item) {
    const [label, cls] = STATUS[item.s] || ["In DB", "status-db"];
    const title = esc(item.t);
    const titleCell = item.u
      ? `<a class="game-link" href="${esc(item.u)}">${title}</a>`
      : `<span class="game-title">${title}</span>`;
    const stores = esc((item.p || []).slice(0, 3).join(" · "));
    return (
      `<tr data-status="${esc(item.s)}">` +
      `<td>${titleCell}<span class="game-stores">${stores}</span></td>` +
      `<td><span class="pill ${cls}">${label}</span></td>` +
      `<td><span class="backend-tag">${esc(item.b || "Auto")}</span></td>` +
      `<td class="game-note">${esc(item.n || "")}</td>` +
      `</tr>`
    );
  }

  function matches(item, tokens) {
    if (!tokens.length) return true;
    const hay = `${item.t} ${item.b || ""} ${item.n || ""} ${(item.p || []).join(" ")} ${
      (STATUS[item.s] || [""])[0]
    }`.toLowerCase();
    return tokens.every((tok) => hay.includes(tok));
  }

  function initCatalog({ input, body, countEl, chips, moreBtn, homeMode }) {
    let allGames = null;
    let activeFilter = "all";
    let showLimit = homeMode ? 12 : 80;

    const params = new URLSearchParams(window.location.search);
    const initialQuery = params.get("q") || "";
    const initialFilter = params.get("filter") || "all";
    if (!homeMode && initialQuery) input.value = initialQuery;
    if (!homeMode && STATUS[initialFilter]) {
      activeFilter = initialFilter;
      chips.forEach((c) => c.classList.toggle("is-active", c.dataset.filter === activeFilter));
    }

    function render() {
      if (!allGames) return;
      const raw = input.value.trim();
      const tokens = raw ? raw.toLowerCase().split(/\s+/) : [];
      let filtered;

      if (homeMode && !tokens.length) {
        filtered = allGames.filter((g) => g.f === 1);
      } else {
        filtered = allGames.filter((g) => {
          if (activeFilter !== "all" && g.s !== activeFilter) return false;
          return matches(g, tokens);
        });
      }

      const slice = filtered.slice(0, showLimit);
      if (slice.length === 0) {
        body.innerHTML =
          `<tr><td colspan="4" class="catalog-empty">No matching games in the catalog. ` +
          `Most standalone, Steam, and GOG Windows games still work in Cellar using the <code>Auto</code> backend.</td></tr>`;
      } else {
        body.innerHTML = slice.map(renderRow).join("");
      }

      if (countEl) {
        if (homeMode && !tokens.length) {
          countEl.textContent = `Showing ${slice.length} featured games of ${allGames.length} in catalog. Type to search all ${allGames.length} titles.`;
        } else if (filtered.length > slice.length) {
          countEl.textContent = `Showing ${slice.length} of ${filtered.length} matching games (${allGames.length} total).`;
        } else {
          countEl.textContent = `Showing ${filtered.length} of ${allGames.length} games.`;
        }
      }

      if (moreBtn) {
        if (homeMode) {
          moreBtn.href = raw ? `games.html?q=${encodeURIComponent(raw)}` : "games.html";
          moreBtn.textContent = raw
            ? `View all ${filtered.length} matches in full catalog →`
            : `Browse all ${allGames.length} games →`;
        } else {
          const hasMore = filtered.length > slice.length;
          moreBtn.hidden = !hasMore;
          if (hasMore) {
            moreBtn.textContent = `Show all ${filtered.length} matches`;
          }
        }
      }
    }

    fetch("games.json")
      .then((res) => (res.ok ? res.json() : Promise.reject(new Error(res.statusText))))
      .then((data) => {
        allGames = data;
        if (!homeMode && (initialQuery || activeFilter !== "all")) {
          render();
        } else if (!homeMode) {
          if (countEl) {
            countEl.textContent = `Showing ${Math.min(showLimit, allGames.length)} of ${allGames.length} games. Search or filter above.`;
          }
          render();
        } else if (input.value.trim()) {
          render();
        }
      })
      .catch(() => {
        // Static pre-rendered HTML table remains intact if games.json cannot load.
      });

    input.addEventListener("input", () => {
      showLimit = homeMode ? 15 : 80;
      render();
    });

    chips.forEach((chip) => {
      chip.addEventListener("click", () => {
        activeFilter = chip.dataset.filter || "all";
        showLimit = 80;
        chips.forEach((c) => c.classList.toggle("is-active", c === chip));
        render();
      });
    });

    if (moreBtn && !homeMode) {
      moreBtn.addEventListener("click", () => {
        showLimit = 10000;
        render();
      });
    }
  }

  const catalogInput = document.getElementById("catalog-search");
  const catalogBody = document.getElementById("catalog-body");
  if (catalogInput && catalogBody) {
    let moreBtn = document.getElementById("catalog-more");
    if (!moreBtn) {
      moreBtn = document.createElement("button");
      moreBtn.type = "button";
      moreBtn.id = "catalog-more";
      moreBtn.className = "button secondary catalog-more";
      moreBtn.hidden = true;
      catalogBody.closest(".table-wrap").insertAdjacentElement("afterend", moreBtn);
    }
    initCatalog({
      input: catalogInput,
      body: catalogBody,
      countEl: document.getElementById("catalog-count"),
      chips: Array.from(document.querySelectorAll(".filter-chip")),
      moreBtn,
      homeMode: false,
    });
  }

  const homeInput = document.getElementById("home-game-search");
  const homeBody = document.getElementById("home-games-body");
  if (homeInput && homeBody) {
    initCatalog({
      input: homeInput,
      body: homeBody,
      countEl: document.getElementById("home-games-count"),
      chips: [],
      moreBtn: document.getElementById("home-games-more"),
      homeMode: true,
    });
  }
})();
