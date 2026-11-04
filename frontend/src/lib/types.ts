export type CageStatus = 'active' | 'empty';

export interface Cage {
  id: number;
  location: string;
  cage_no: string;
  status: CageStatus;
  cycle_days: number;
}

export type RowColor = 'green' | 'yellow' | 'red' | 'grey';

export interface Clean {
  id: number;
  cage_id: number;
  task_type: string;
  done_at: string;
  done_by: string;
}

