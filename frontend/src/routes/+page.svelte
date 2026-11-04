<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import { cages, adminMode, volunteerPin } from '$lib/store';
  import type { Cage, RowColor } from '$lib/types';

  let mode: 'view' | 'admin' | 'volunteer' = 'view';
  let passwordInput = '';
  let pinInput = '';
  let adminError = '';
  let pinError = '';
  let newLoc = '';
  let newCage = '';
  let taskType = 'bedding';
  let doneBy = '';
  let dark = localStorage.getItem('theme') === 'dark';

  function rowColor(c: Cage, lastClean: string | undefined): RowColor {
    if (c.status === 'empty') return 'grey';
    if (!lastClean) return 'red';
    const days = (Date.now() - new Date(lastClean).getTime()) / 86400000;
    if (days > c.cycle_days) return 'red';
    if (days > c.cycle_days * 0.7) return 'yellow';
    return 'green';
  }

  async function refresh() {
    const list = await api.listCages();
    cages.set(list);
  }

  async function tryAdmin() {
    try {
      await api.adminLogin(passwordInput);
      mode = 'admin';
      adminError = '';
    } catch {
      adminError = 'Wrong password';
    }
  }

  async function tryPin() {
    try {
      await api.pinCheck(pinInput);
      mode = 'volunteer';
      volunteerPin.set(pinInput);
      pinError = '';
    } catch {
      pinError = 'Wrong PIN';
    }
  }

  async function addCage() {
    if (!newLoc || !newCage) return;
    await api.createCage({ location: newLoc, cage_no: newCage });
    newLoc = ''; newCage = '';
    await refresh();
  }

  async function removeCage(id: number) {
    await api.deleteCage(id);
    await refresh();
  }

  async function logClean(c: Cage) {
    if (mode !== 'volunteer') return;
    await api.logClean(c.id, taskType, doneBy || 'volunteer');
    await refresh();
  }

  function toggleDark() {
    dark = !dark;
    localStorage.setItem('theme', dark ? 'dark' : 'light');
  }

  onMount(() => {
    refresh();
    const ws = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`);
    ws.onmessage = () => refresh();
  });

  $effect(() => {
    document.documentElement.classList.toggle('dark', dark);
  });
</script>

<div class="app">
  <h1>🐾 Ferret Cage Cleaning Tracker</h1>

  <div class="mode-bar">
    <button onclick={toggleDark}>
      {dark ? '☀️ Light' : '🌙 Dark'}
    </button>
    <span class="spacer"></span>
    {#if mode === 'view'}
      <button onclick={() => (mode = 'admin')}>Admin</button>
      <button onclick={() => (mode = 'volunteer')}>Volunteer</button>
    {:else if mode === 'admin'}
      <span class="badge admin">Admin mode</span>
      <button onclick={() => (mode = 'view')}>Exit admin</button>
    {:else}
      <span class="badge vol">Volunteer mode</span>
      <button onclick={() => (mode = 'view')}>Exit</button>
    {/if}
  </div>

  {#if mode === 'view'}
    <div class="login">
      <div>
        <h3>Admin</h3>
        <input type="password" bind:value={passwordInput} placeholder="password" />
        <button onclick={tryAdmin}>Enter</button>
        {#if adminError}<p class="err">{adminError}</p>{/if}
      </div>
      <div>
        <h3>Volunteer</h3>
        <input type="password" bind:value={pinInput} placeholder="PIN" />
        <button onclick={tryPin}>Enter</button>
        {#if pinError}<p class="err">{pinError}</p>{/if}
      </div>
    </div>
  {/if}

  {#if mode === 'admin'}
    <div class="add-cage">
      <input bind:value={newLoc} placeholder="Location" />
      <input bind:value={newCage} placeholder="Cage no (e.g. 3 T)" />
      <button onclick={addCage}>Add cage</button>
    </div>
  {/if}

  {#if mode === 'volunteer'}
    <div class="task-picker">
      <label>Task:
        <select bind:value={taskType}>
          <option value="bedding">Bedding</option>
          <option value="water">Water</option>
          <option value="food">Food</option>
        </select>
      </label>
      <input bind:value={doneBy} placeholder="Your initials" />
    </div>
  {/if}

  <table>
    <thead>
      <tr><th>Location</th><th>Cage</th><th>Status</th><th>Last clean</th><th></th></tr>
    </thead>
    <tbody>
      {#each $cages as c}
        <tr class:row-color={rowColor(c, undefined)}>
          <td>{c.location}</td>
          <td>{c.cage_no}</td>
          <td>{c.status}</td>
          <td>—</td>
          <td>
            {#if mode === 'volunteer'}
              <button onclick={() => logClean(c)}>✓ Clean</button>
            {/if}
            {#if mode === 'admin'}
              <button onclick={() => removeCage(c.id)}>✕</button>
            {/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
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
    max-width: 900px; margin: 0 auto; padding: 1rem;
    font-family: sans-serif;
    background: var(--bg); color: var(--text);
    min-height: 100vh;
  }
  .mode-bar { display: flex; gap: 0.5rem; margin: 1rem 0; align-items: center; }
  .spacer { flex: 1; }
  .badge { padding: 2px 8px; border-radius: 4px; color: white; }
  .admin { background: #2563eb; }
  .vol { background: #16a34a; }
  .login { display: flex; gap: 2rem; margin: 1rem 0; }
  .login div { border: 1px solid var(--border); padding: 1rem; border-radius: 6px; }
  .err { color: #dc2626; font-size: 0.8rem; }
  .add-cage, .task-picker { display: flex; gap: 0.5rem; margin: 1rem 0; }
  table { width: 100%; border-collapse: collapse; }
  th, td { border: 1px solid var(--border); padding: 8px; text-align: left; }
  tbody tr:nth-child(even) { background: var(--row-alt); }
  .green { background: var(--green) !important; }
  .yellow { background: var(--yellow) !important; }
  .red { background: var(--red) !important; }
  .grey { background: var(--grey) !important; }
  input, select, button {
    background: var(--bg); color: var(--text);
    border: 1px solid var(--border); border-radius: 4px; padding: 4px 8px;
  }
</style>

