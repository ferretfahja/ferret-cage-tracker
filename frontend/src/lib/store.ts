import { writable } from 'svelte/store';
import type { Cage } from './types';

export const cages = writable<Cage[]>([]);
export const adminMode = writable(false);
export const volunteerPin = writable<string | null>(null);
export const lastCleans = writable<Record<number, string>>({});

