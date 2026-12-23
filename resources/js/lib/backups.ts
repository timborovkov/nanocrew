import { fileSize } from '@/lib/files';
import type { BackupsCard, BackupStep, SavedBackup } from '@/lib/types';

/** What the server is doing for a backup, in words. */
export function stepText(step: BackupStep): string {
    switch (step.step) {
        case 'database':
            return 'Copying the database';
        case 'uploads':
            return 'Adding the files you sent';
        case 'nanos':
            return `Adding nanos’ files, ${step.number} of ${step.of}`;
        case 'checking':
            return 'Checking it';
    }
}

/** What kind of backup it is, and what's in it. */
export function savedText({ bytes, automatic, expires, kept, workspaces }: SavedBackup): string {
    const kinds = [
        fileSize(bytes),
        automatic ? 'Automatic' : 'By hand',
        workspaces ? 'With nanos’ files' : 'Without nanos’ files',
    ];

    // Such as one from before this install was restored...
    if (automatic && !expires && !kept) {
        kinds.push('Stays until you delete it');
    }

    return kinds.join(' · ');
}

/** How much room this many backups take, going by the newest one. */
export function roomText(keep: number, { saved, free_bytes }: BackupsCard): string | null {
    const last = saved[0];

    if (!last || free_bytes === null || !Number.isInteger(keep) || keep < 1) {
        return null;
    }

    // An old one only goes once the new one is there...
    return `At the size of the newest, that takes up to ${fileSize(last.bytes * (keep + 1))}. ${fileSize(free_bytes)} is free now.`;
}
