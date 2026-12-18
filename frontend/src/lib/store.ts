import { writable } from 'svelte/store';
import type { Cage } from './types';

export const cages = writable<Cage[]>([]);
