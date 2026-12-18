export type CageStatus = 'active' | 'empty';

export interface Cage {
  id: number;
  location: string;
  cage_no: string;
  status: CageStatus;
  cycle_days: number;
  last_clean: string | null;
  last_bedding: string | null;
  last_water: string | null;
  last_food: string | null;
}

export type RowColor = 'green' | 'yellow' | 'red' | 'grey';
