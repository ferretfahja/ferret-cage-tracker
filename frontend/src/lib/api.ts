import type { Cage, TaskType } from "$lib/types";

const BASE = "/api";

export interface CageInput {
  location: string;
  cage_no: string;
  status?: string;
  cycle_days?: number;
}

export class ApiError extends Error {
  status: number;

  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

// Admin password or volunteer PIN, held in memory only and sent with each request.
let credential: string | null = null;

export function setCredential(value: string | null) {
  credential = value;
}

async function request<T = unknown>(path: string, init?: RequestInit): Promise<T | null> {
  const res = await fetch(BASE + path, {
    headers: {
      "Content-Type": "application/json",
      ...(credential ? { Authorization: `Bearer ${credential}` } : {}),
    },
    ...init,
  });
  if (!res.ok) throw new ApiError(res.status, await res.text());
  if (res.status === 204) return null;
  const text = await res.text();
  return text ? (JSON.parse(text) as T) : null;
}

export const api = {
  listCages: () => request<Cage[]>("/cages"),

  createCage: (cage: CageInput) =>
    request("/cages", { method: "POST", body: JSON.stringify(cage) }),

  updateCage: (id: number, cage: CageInput) =>
    request(`/cages/${id}`, { method: "PUT", body: JSON.stringify(cage) }),

  deleteCage: (id: number) => request(`/cages/${id}`, { method: "DELETE" }),

  logCleans: (cageIds: number[], taskTypes: TaskType[], doneBy: string) =>
    request("/cleans", {
      method: "POST",
      body: JSON.stringify({ cage_ids: cageIds, task_types: taskTypes, done_by: doneBy }),
    }),

  adminLogin: (password: string) =>
    request<boolean>("/admin/login", {
      method: "POST",
      body: JSON.stringify({ password }),
    }),

  pinCheck: (pin: string) =>
    request<boolean>("/pin/check", {
      method: "POST",
      body: JSON.stringify({ pin }),
    }),
};
