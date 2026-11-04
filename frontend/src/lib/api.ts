import type { Cage } from './types';

const BASE = '/api';

async function req(path: string, opts?: RequestInit) {
  const res = await fetch(BASE + path, {
    headers: { 'Content-Type': 'application/json' },
    ...opts,
  });
  if (!res.ok) throw new Error(await res.text());
  return res.status === 204 ? null : res.json();
}

export const api = {
  listCages: () => req('/cages') as Promise<Cage[]>,
  createCage: (c: { location: string; cage_no: string }) =>
    req('/cages', { method: 'POST', body: JSON.stringify(c) }),
  deleteCage: (id: number) => req(`/cages/${id}`, { method: 'DELETE' }),
  logClean: (id: number, task_type: string, done_by: string) =>
    req(`/cages/${id}/clean`, { method: 'POST', body: JSON.stringify({ task_type, done_by }) }),
  adminLogin: (password: string) =>
    req('/admin/login', { method: 'POST', body: JSON.stringify({ password }) }),
  pinCheck: (pin: string) =>
    req('/pin/check', { method: 'POST', body: JSON.stringify({ pin }) }),
};

