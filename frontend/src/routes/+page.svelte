<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import { cages, volunteerPin } from "$lib/store";
  import type { Cage, RowColor } from "$lib/types";

  let mode = $state<"view" | "admin" | "volunteer">("view");
  let loginTarget = $state<"admin" | "volunteer" | null>(null);
  let passwordInput = $state("");
  let pinInput = $state("");
  let initialsInput = $state("");
  let adminError = $state("");
  let pinError = $state("");
  let newLoc = $state("");
  let newCage = $state("");
  let taskType = $state("bedding");
  let doneBy = $state(localStorage.getItem("volunteerInitials") ?? "");
  let cleanError = $state("");
  let dark = $state(localStorage.getItem("theme") === "dark");
  let editingId = $state<number | null>(null);
  let confirmCage = $state<Cage | null>(null);

  function editCage(c: Cage) {
    editingId = c.id;
    newLoc = c.location;
    newCage = c.cage_no;
  }

  async function saveCage() {
    if (editingId === null || !newLoc || !newCage) return;
    await api.updateCage(editingId, { location: newLoc, cage_no: newCage });
    editingId = null;
    newLoc = "";
    newCage = "";
    await refresh();
  }

  function taskColor(doneAt: string | undefined, cycleDays: number): RowColor {
    if (!doneAt) return "red";
    const days = (Date.now() - new Date(doneAt).getTime()) / 86400000;
    if (days > cycleDays) return "red";
    if (days > cycleDays * 0.7) return "yellow";
    return "green";
  }

  function fmtDate(d: string | undefined): string {
    return d ? new Date(d).toLocaleDateString() : "—";
  }

  async function refresh() {
    const list = await api.listCages();
    cages.set(list);
  }

  async function tryAdmin() {
    try {
      await api.adminLogin(passwordInput);
      mode = "admin";
      loginTarget = null;
      adminError = "";
    } catch {
      adminError = "Wrong password";
    }
  }

  async function tryPin() {
    try {
      await api.pinCheck(pinInput);
      mode = "volunteer";
      volunteerPin.set(pinInput);
      const initials = initialsInput.trim().toUpperCase();
      if (initials) {
        localStorage.setItem("volunteerInitials", initials);
        doneBy = initials;
      }
      loginTarget = null;
      pinError = "";
    } catch {
      pinError = "Wrong PIN";
    }
  }

  async function addCage() {
    if (!newLoc || !newCage) return;
    await api.createCage({ location: newLoc, cage_no: newCage });
    newLoc = "";
    newCage = "";
    await refresh();
  }

  async function removeCage(id: number) {
    await api.deleteCage(id);
    await refresh();
  }

  function requestClean(c: Cage) {
    if (mode !== "volunteer") return;
    cleanError = "";
    confirmCage = c;
  }

  async function confirmClean() {
    if (!confirmCage) return;
    const initials = doneBy.trim().toUpperCase();
    if (!initials) {
      cleanError = "Enter your initials";
      return;
    }
    const c = confirmCage;
    confirmCage = null;
    cleanError = "";
    localStorage.setItem("volunteerInitials", initials);
    doneBy = initials;
    await api.logClean(c.id, taskType, initials);
    await refresh();
  }

  function toggleDark() {
    dark = !dark;
    localStorage.setItem("theme", dark ? "dark" : "light");
  }

  function onOverlayKey(e: KeyboardEvent, close: () => void) {
    if (e.key === "Escape") close();
  }

  onMount(() => {
    refresh();
    let ws: WebSocket | null = null;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let closed = false;

    function connect() {
      if (closed) return;
      ws = new WebSocket(
        `${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/ws`,
      );
      ws.onmessage = () => refresh();
      ws.onclose = () => {
        if (!closed) timer = setTimeout(connect, 2000);
      };
    }
    connect();

    return () => {
      closed = true;
      if (timer) clearTimeout(timer);
      ws?.close();
    };
  });

  $effect(() => {
    document.documentElement.classList.toggle("dark", dark);
  });
</script>

<div class="app">
  <h1>🐾 Ferret Cage Cleaning Tracker</h1>

  <div class="mode-bar">
    <button onclick={toggleDark}>
      {dark ? "☀️ Light" : "🌙 Dark"}
    </button>
    <span class="spacer"></span>
    {#if mode === "view"}
      <button onclick={() => (loginTarget = "admin")}>Admin</button>
      <button onclick={() => (loginTarget = "volunteer")}>Volunteer</button>
    {:else if mode === "admin"}
      <span class="badge admin">Admin mode</span>
      <button onclick={() => (mode = "view")}>Exit admin</button>
    {:else}
      <span class="badge vol">Volunteer mode</span>
      <button onclick={() => (mode = "view")}>Exit</button>
    {/if}
  </div>

  {#if mode === "admin"}
    <div class="add-cage">
      <input bind:value={newLoc} placeholder="Location" />
      <input bind:value={newCage} placeholder="Cage no (e.g. 3 T)" />
      {#if editingId !== null}
        <button onclick={saveCage}>Save cage</button>
        <button
          class="ghost"
          onclick={() => {
            editingId = null;
            newLoc = "";
            newCage = "";
          }}>Cancel</button
        >
      {:else}
        <button onclick={addCage}>Add cage</button>
      {/if}
    </div>
  {/if}

  <table>
    <thead>
      <tr>
        <th>Location</th><th>Cage</th><th>Bedding</th><th>Water</th><th>Food</th>
        {#if mode === "admin"}<th>Cycle</th>{/if}
        <th></th>
      </tr>
    </thead>
    <tbody>
      {#each $cages as c}
        <tr class:grey={c.status === "empty"}>
          <td class="loc">{c.location}</td>
          <td class="cage-no">{c.cage_no}</td>
          <td class={c.status === "empty" ? "grey" : taskColor(c.last_bedding, c.cycle_days)}>
            {fmtDate(c.last_bedding)}
          </td>
          <td class={c.status === "empty" ? "grey" : taskColor(c.last_water, c.cycle_days)}>
            {fmtDate(c.last_water)}
          </td>
          <td class={c.status === "empty" ? "grey" : taskColor(c.last_food, c.cycle_days)}>
            {fmtDate(c.last_food)}
          </td>
          {#if mode === "admin"}
            <td>{c.cycle_days} days</td>
          {/if}
          <td>
            {#if mode === "volunteer"}
              <button onclick={() => requestClean(c)}>✓ Clean</button>
            {/if}
            {#if mode === "admin"}
              <button onclick={() => editCage(c)}>✏️</button>
              <button onclick={() => removeCage(c.id)}>✕</button>
            {/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>

  {#if confirmCage}
    <div
      class="overlay"
      role="presentation"
      onclick={() => (confirmCage = null)}
      onkeydown={(e) => onOverlayKey(e, () => (confirmCage = null))}
    >
      <div
        class="modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="clean-title"
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
        onkeydown={(e) => e.stopPropagation()}
      >
        <h3 id="clean-title">Log a clean</h3>
        <p class="confirm-text">{confirmCage.location} · Cage {confirmCage.cage_no}</p>

        <label class="field">
          Task
          <select bind:value={taskType}>
            <option value="bedding">Bedding</option>
            <option value="water">Water</option>
            <option value="food">Food</option>
          </select>
        </label>

        <label class="field">
          Initials
          <input bind:value={doneBy} placeholder="Your initials" maxlength="3" />
        </label>

        {#if cleanError}<p class="err">{cleanError}</p>{/if}

        <button onclick={confirmClean}>✓ Confirm</button>
        <button class="ghost" onclick={() => (confirmCage = null)}>Cancel</button>
      </div>
    </div>
  {/if}

  {#if loginTarget}
    <div
      class="overlay"
      role="presentation"
      onclick={() => (loginTarget = null)}
      onkeydown={(e) => onOverlayKey(e, () => (loginTarget = null))}
    >
      <div
        class="modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="login-title"
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
        onkeydown={(e) => e.stopPropagation()}
      >
        <h3 id="login-title">
          {loginTarget === "admin" ? "Admin password" : "Volunteer PIN"}
        </h3>
        {#if loginTarget === "admin"}
          <input type="password" bind:value={passwordInput} placeholder="password" />
        {:else}
          <input type="password" bind:value={pinInput} placeholder="PIN" />
          <input bind:value={initialsInput} placeholder="Your initials" maxlength="3" />
        {/if}
        <button onclick={loginTarget === "admin" ? tryAdmin : tryPin}>Enter</button>
        {#if loginTarget === "admin" && adminError}
          <p class="err">{adminError}</p>
        {/if}
        {#if loginTarget === "volunteer" && pinError}
          <p class="err">{pinError}</p>
        {/if}
        <button class="ghost" onclick={() => (loginTarget = null)}>Cancel</button>
      </div>
    </div>
  {/if}
</div>

<style>
  :global(:root) {
    --bg: #ffffff;
    --text: #1f2937;
    --border: #d1d5db;
    --row-alt: #f9fafb;
    --green: #dcfce7;
    --yellow: #fef9c3;
    --red: #fee2e2;
    --grey: #f3f4f6;
  }
  :global(.dark) {
    --bg: #111827;
    --text: #e5e7eb;
    --border: #374151;
    --row-alt: #1f2937;
    --green: #14532d;
    --yellow: #713f12;
    --red: #7f1d1d;
    --grey: #374151;
  }

  .app {
    max-width: 900px;
    margin: 0 auto;
    padding: 1rem;
    font-family: sans-serif;
    background: var(--bg);
    color: var(--text);
    min-height: 100vh;
  }
  .mode-bar {
    display: flex;
    gap: 0.5rem;
    margin: 1rem 0;
    align-items: center;
  }
  .spacer {
    flex: 1;
  }
  .badge {
    padding: 2px 8px;
    border-radius: 4px;
    color: white;
  }
  .admin {
    background: #2563eb;
  }
  .vol {
    background: #16a34a;
  }
  .add-cage {
    display: flex;
    gap: 0.5rem;
    margin: 1rem 0;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    border: 1px solid var(--border);
    padding: 8px;
    text-align: left;
  }
  tbody tr:nth-child(even) {
    background: var(--row-alt);
  }
  .green {
    background: var(--green) !important;
  }
  .yellow {
    background: var(--yellow) !important;
  }
  .red {
    background: var(--red) !important;
  }
  .grey {
    background: var(--grey) !important;
  }
  input,
  select,
  button {
    background: var(--bg);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 4px 8px;
  }
  button {
    background: #2563eb;
    color: #fff;
    border: none;
    border-radius: 6px;
    padding: 10px 16px;
    font-weight: 500;
    cursor: pointer;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.2);
    transition:
      box-shadow 0.2s,
      background 0.2s;
  }
  button:hover {
    background: #1d4ed8;
    box-shadow: 0 3px 6px rgba(0, 0, 0, 0.25);
  }
  button:active {
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.3);
    transform: translateY(1px);
  }
  button:disabled {
    background: #9ca3af;
    box-shadow: none;
    cursor: not-allowed;
  }
  button.ghost {
    background: transparent;
    color: var(--text);
    border: 1px solid var(--border);
    box-shadow: none;
  }

  .overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.5);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 50;
  }
  .modal {
    background: var(--bg);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 1.5rem;
    width: min(90vw, 340px);
    box-shadow: 0 10px 25px rgba(0, 0, 0, 0.3);
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }
  .modal h3 {
    margin: 0;
  }
  .confirm-text {
    margin: 0;
    font-size: 1.1rem;
    font-weight: 600;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 0.85rem;
    text-align: left;
  }
  .field select,
  .field input {
    min-height: 44px;
    font-size: 16px;
  }
  .err {
    color: #dc2626;
    font-size: 0.8rem;
    margin: 0;
  }

  @media (max-width: 720px) {
    .app {
      padding: 0.5rem;
    }
    h1 {
      font-size: 1.2rem;
    }
    table {
      display: block;
      overflow-x: auto;
      white-space: nowrap;
    }
    th,
    td {
      padding: 6px;
    }
    /* cage # pinned, location scrolls */
    th:nth-child(2),
    td:nth-child(2) {
      position: sticky;
      left: 0;
      background: var(--bg);
      z-index: 1;
    }
    tbody tr:nth-child(even) td:nth-child(2) {
      background: var(--row-alt);
    }
    button,
    select,
    input {
      min-height: 44px;
      font-size: 16px;
    }
    .add-cage {
      flex-wrap: wrap;
    }
  }
</style>