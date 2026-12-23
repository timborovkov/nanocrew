import { describe, expect, test } from 'bun:test';

import { roomText, savedText, stepText } from '@/lib/backups';
import type { BackupsCard, SavedBackup } from '@/lib/types';

const saved: SavedBackup = {
    name: 'nanocrew-0.1.0-20261230-030000.tar',
    bytes: 3 * 1024 * 1024,
    made_at: '2026-12-30T03:00:00Z',
    automatic: true,
    expires: true,
    kept: null,
    workspaces: true,
};

const card: BackupsCard = {
    schedule: { enabled: true, days: [1], time: '03:00', keep: 7, next_run_at: null },
    last: null,
    making: null,
    saved: [saved],
    free_bytes: 20 * 1024 ** 3,
    problem: null,
    files_at: null,
};

test('a step says how far it is', () => {
    expect(stepText({ step: 'nanos', number: 2, of: 5 })).toBe('Adding nanos’ files, 2 of 5');
    expect(stepText({ step: 'checking' })).toBe('Checking it');
});

test('a backup says what it is', () => {
    expect(savedText(saved)).toBe('3 MB · Automatic · With nanos’ files');
    expect(savedText({ ...saved, automatic: false, expires: false, workspaces: false })).toBe(
        '3 MB · By hand · Without nanos’ files',
    );
    expect(savedText({ ...saved, expires: false })).toEndWith('Stays until you delete it');
    // The reason says that already...
    expect(savedText({ ...saved, expires: false, kept: 'Kept, because' })).toEndWith('files');
});

describe('room', () => {
    test('counts the new one next to those that stay', () => {
        expect(roomText(7, card)).toBe(
            'At the size of the newest, that takes up to 24 MB. 20 GB is free now.',
        );
    });

    test('is unknown without a backup or a number', () => {
        expect(roomText(7, { ...card, saved: [] })).toBeNull();
        expect(roomText(7, { ...card, free_bytes: null })).toBeNull();
        expect(roomText(Number.NaN, card)).toBeNull();
    });
});
