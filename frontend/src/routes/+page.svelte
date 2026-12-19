<script lang="ts">
  import { onMount } from "svelte";
  import { api, ApiError, setCredential } from "$lib/api";
  import { cages } from "$lib/store";
  import type { Cage, RowColor, TaskType } from "$lib/types";

  let mode = $state<"view" | "admin" | "volunteer">("view");
  let loginTarget = $state<"admin" | "volunteer" | null>(null);
  let passwordInput = $state("");
  let pinInput = $state("");
  let initialsInput = $state("");
  let adminError = $state("");
  let pinError = $state("");
  let newLoc = $state("");
  let newCage = $state("");
  let taskTypes = $state<TaskType[]>([]);
  let selectedIds = $state<number[]>([]);
  let dueOnly = $state(false);
  let doneBy = $state(localStorage.getItem("volunteerInitials") ?? "");
  let cleanError = $state("");
  let cageError = $state("");
  let dark = $state(localStorage.getItem("theme") === "dark");
  let editingId = $state<number | null>(null);
  let cleanTargets = $state<Cage[]>([]);

  const TASKS: { type: TaskType; label: string }[] = [
    { type: "bedding", label: "Bedding" },
    { type: "water", label: "Water" },
    { type: "food", label: "Food" },
  ];

  let dueCages = $derived($cages.filter(needsCleaning));
  // The due list is grouped by room, so volunteers can work through one at a time.
  let visibleCages = $derived(
    dueOnly
      ? dueCages.toSorted((a, b) => a.location.localeCompare(b.location))
      : $cages,
  );
  // Live updates can remove a ticked cage from view, so only count visible ones.
  let selectedCages = $derived(visibleCages.filter((c) => selectedIds.includes(c.id)));

  function editCage(c: Cage) {
    editingId = c.id;
    newLoc = c.location;
    newCage = c.cage_no;
  }

  function resetCageForm() {
    editingId = null;
    newLoc = "";
    newCage = "";
  }

  function errorText(err: unknown): string {
    if (err instanceof ApiError && err.status === 401) {
      return "Not authorized. Exit and log in again.";
    }
    return "Couldn't save. Check your connection and try again.";
  }

  async function cageAction(action: () => Promise<unknown>): Promise<boolean> {
    cageError = "";
    try {
      await action();
      await refresh();
      return true;
    } catch (err) {
      cageError = errorText(err);
      return false;
    }
  }

  function exitMode() {
    mode = "view";
    setCredential(null);
    cageError = "";
    selectedIds = [];
    resetCageForm();
  }

  async function saveCage() {
    if (editingId === null || !newLoc || !newCage) return;
    const id = editingId;
    const saved = await cageAction(() =>
      api.updateCage(id, { location: newLoc, cage_no: newCage }),
    );
    if (saved) resetCageForm();
  }

  function taskColor(doneAt: string | null, cycleDays: number): RowColor {
    if (!doneAt) return "red";
    const days = (Date.now() - new Date(doneAt).getTime()) / 86400000;
    if (days > cycleDays) return "red";
    if (days > cycleDays * 0.7) return "yellow";
    return "green";
  }

  function needsCleaning(c: Cage): boolean {
    if (c.status === "empty") return false;
    return [c.last_bedding, c.last_water, c.last_food].some(
      (done) => taskColor(done, c.cycle_days) !== "green",
    );
  }

  function fmtDate(d: string | null): string {
    return d ? new Date(d).toLocaleDateString() : "—";
  }

  async function refresh() {
    cages.set((await api.listCages()) ?? []);
  }

  async function tryAdmin() {
    try {
      await api.adminLogin(passwordInput);
      setCredential(passwordInput);
      passwordInput = "";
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
      setCredential(pinInput);
      pinInput = "";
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
    const added = await cageAction(() =>
      api.createCage({ location: newLoc, cage_no: newCage }),
    );
    if (added) resetCageForm();
  }

  async function removeCage(c: Cage) {
    const name = `${c.location} · Cage ${c.cage_no}`;
    if (!confirm(`Delete ${name} and its cleaning history? This can't be undone.`)) return;
    const removed = await cageAction(() => api.deleteCage(c.id));
    if (removed && editingId === c.id) resetCageForm();
  }

  function requestClean(targets: Cage[]) {
    if (mode !== "volunteer") return;
    cleanError = "";
    cleanTargets = targets;
  }

  async function confirmClean() {
    const initials = doneBy.trim().toUpperCase();
    if (!taskTypes.length) {
      cleanError = "Pick at least one task";
      return;
    }
    if (!initials) {
      cleanError = "Enter your initials";
      return;
    }
    cleanError = "";
    localStorage.setItem("volunteerInitials", initials);
    doneBy = initials;
    try {
      await api.logCleans(cleanTargets.map((c) => c.id), taskTypes, initials);
    } catch (err) {
      cleanError = errorText(err);
      return;
    }
    cleanTargets = [];
    selectedIds = [];
    taskTypes = [];
    await refresh();
  }

  function toggleDark() {
    dark = !dark;
    localStorage.setItem("theme", dark ? "dark" : "light");
  }

  function closeDialogs() {
    cleanTargets = [];
    loginTarget = null;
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
      // Catch up on anything logged while disconnected.
      ws.onopen = () => refresh();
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

<!-- Focusable so a tap shows the initials on phones, where there is no hover. -->
{#snippet cleanDate(date: string | null, by: string | null)}
  {#if date && by}
    <button type="button" class="date" aria-label={`${fmtDate(date)}, cleaned by ${by}`}>
      {fmtDate(date)}
      <span class="tip" aria-hidden="true">by {by}</span>
    </button>
  {:else}
    {fmtDate(date)}
  {/if}
{/snippet}

<svelte:window onkeydown={(e) => e.key === "Escape" && closeDialogs()} />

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
      <button onclick={exitMode}>Exit admin</button>
    {:else}
      <span class="badge vol">Volunteer mode</span>
      <button onclick={exitMode}>Exit</button>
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
          onclick={resetCageForm}>Cancel</button
        >
      {:else}
        <button onclick={addCage}>Add cage</button>
      {/if}
    </div>
    {#if cageError}<p class="err">{cageError}</p>{/if}
  {/if}

  <label class="due-toggle">
    <input type="checkbox" bind:checked={dueOnly} />
    Only show cages that need cleaning ({dueCages.length})
  </label>

  {#if dueOnly && !dueCages.length}
    <p>All caught up. Nothing needs cleaning.</p>
  {/if}

  <table>
    <thead>
      <tr>
        {#if mode === "volunteer"}<th><span class="sr-only">Select</span></th>{/if}
        <th class="cage-no">Cage</th><th>Location</th><th>Bedding</th><th>Water</th><th>Food</th>
        {#if mode === "admin"}<th>Cycle</th>{/if}
        <th></th>
      </tr>
    </thead>
    <tbody>
      {#each visibleCages as c (c.id)}
        <tr class:grey={c.status === "empty"}>
          {#if mode === "volunteer"}
            <td class="pick">
              <input
                type="checkbox"
                value={c.id}
                bind:group={selectedIds}
                aria-label={`Select ${c.location}, cage ${c.cage_no}`}
              />
            </td>
          {/if}
          <td class="cage-no">{c.cage_no}</td>
          <td class="loc">{c.location}</td>
          <td class={c.status === "empty" ? "grey" : taskColor(c.last_bedding, c.cycle_days)}>
            {@render cleanDate(c.last_bedding, c.last_bedding_by)}
          </td>
          <td class={c.status === "empty" ? "grey" : taskColor(c.last_water, c.cycle_days)}>
            {@render cleanDate(c.last_water, c.last_water_by)}
          </td>
          <td class={c.status === "empty" ? "grey" : taskColor(c.last_food, c.cycle_days)}>
            {@render cleanDate(c.last_food, c.last_food_by)}
          </td>
          {#if mode === "admin"}
            <td>{c.cycle_days} days</td>
          {/if}
          <td>
            {#if mode === "volunteer"}
              <button onclick={() => requestClean([c])}>✓ Clean</button>
            {/if}
            {#if mode === "admin"}
              <button onclick={() => editCage(c)}>✏️</button>
              <button onclick={() => removeCage(c)}>✕</button>
            {/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>

  {#if mode === "volunteer" && selectedCages.length}
    <div class="log-bar">
      <button onclick={() => requestClean(selectedCages)}>
        ✓ Log {selectedCages.length} {selectedCages.length === 1 ? "cage" : "cages"}
      </button>
      <button class="ghost" onclick={() => (selectedIds = [])}>Clear</button>
    </div>
  {/if}

  {#if cleanTargets.length}
    <div
      class="overlay"
      role="presentation"
      onclick={(e) => e.target === e.currentTarget && closeDialogs()}
    >
      <div
        class="modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="clean-title"
        tabindex="-1"
      >
        <h3 id="clean-title">Log a clean</h3>
        <p class="confirm-text">
          {#if cleanTargets.length === 1}
            {cleanTargets[0].location} · Cage {cleanTargets[0].cage_no}
          {:else}
            {cleanTargets.length} cages: {cleanTargets.map((c) => c.cage_no).join(", ")}
          {/if}
        </p>

        <fieldset>
          <legend>What did you do?</legend>
          {#each TASKS as task}
            <label>
              <input type="checkbox" value={task.type} bind:group={taskTypes} />
              {task.label}
            </label>
          {/each}
        </fieldset>

        <label class="field">
          Initials
          <input bind:value={doneBy} placeholder="Your initials" maxlength="3" />
        </label>

        {#if cleanError}<p class="err">{cleanError}</p>{/if}

        <button onclick={confirmClean}>✓ Confirm</button>
        <button class="ghost" onclick={closeDialogs}>Cancel</button>
      </div>
    </div>
  {/if}

  {#if loginTarget}
    <div
      class="overlay"
      role="presentation"
      onclick={(e) => e.target === e.currentTarget && closeDialogs()}
    >
      <div
        class="modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="login-title"
        tabindex="-1"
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
  .cage-no {
    font-weight: 700;
  }
  /* Fits "Rescue Room"; longer room names wrap. */
  .loc {
    width: calc(12ch + 17px); /* text plus padding and border */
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
  button.date {
    position: relative;
    min-height: 0;
    padding: 0;
    background: none;
    color: inherit;
    font: inherit;
    border-radius: 0;
    box-shadow: none;
    transform: none;
    text-decoration: underline dotted;
    text-underline-offset: 3px;
  }
  .tip {
    display: none;
    position: absolute;
    bottom: calc(100% + 4px);
    left: 0;
    padding: 4px 8px;
    border-radius: 4px;
    background: var(--text);
    color: var(--bg);
    font-size: 0.8rem;
    white-space: nowrap;
    pointer-events: none;
    z-index: 2;
  }
  button.date:hover .tip,
  button.date:focus .tip {
    display: block;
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
  fieldset {
    margin: 0;
    padding: 0.25rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  fieldset label,
  .due-toggle {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    min-height: 44px;
    cursor: pointer;
  }
  input[type="checkbox"] {
    width: 22px;
    height: 22px;
    min-height: 0;
    margin: 0;
    flex: none;
  }
  .pick {
    text-align: center;
  }
  .log-bar {
    position: sticky;
    bottom: 0;
    display: flex;
    gap: 0.5rem;
    padding: 0.75rem 0;
    background: var(--bg);
    border-top: 1px solid var(--border);
    z-index: 3;
  }
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 0.85rem;
    text-align: left;
  }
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
    .loc {
      white-space: normal;
    }
    /* cage # pinned, location scrolls */
    .cage-no {
      position: sticky;
      left: 0;
      background: var(--bg);
      z-index: 1;
    }
    tbody tr:nth-child(even) .cage-no {
      background: var(--row-alt);
    }
    button:not(.date),
    input:not([type="checkbox"]) {
      min-height: 44px;
      font-size: 16px;
    }
    .add-cage {
      flex-wrap: wrap;
    }
  }
</style>
