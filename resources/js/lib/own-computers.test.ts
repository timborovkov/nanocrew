import { expect, test } from 'bun:test';

import { downloadCommand, howItIs, newComputer } from '@/lib/own-computers';
import type { OwnComputer } from '@/lib/own-computers';

const STUDIO: OwnComputer = {
    id: 3,
    name: 'Studio',
    system: 'macOS 15.2',
    runs_as: 'mara',
    version: '0.1.0',
    note: '',
    asks: true,
    all_nanos: false,
    nano_ids: [],
    is_connected: true,
    paused: false,
    replaced_at: null,
    last_seen_at: '2026-12-21T10:00:00Z',
    running: 0,
};

test('it says how a computer is', () => {
    const now = new Date('2026-12-27T10:00:00Z');

    expect(howItIs(STUDIO)).toBe('Connected.');
    expect(howItIs({ ...STUDIO, running: 1 })).toBe('Connected. 1 command runs there now.');
    expect(howItIs({ ...STUDIO, running: 2 })).toBe('Connected. 2 commands run there now.');
    expect(howItIs({ ...STUDIO, paused: true, running: 1 })).toStartWith('Stopped there.');
    expect(howItIs({ ...STUDIO, is_connected: false }, now)).toStartWith(
        'Not connected. Last seen ',
    );
    expect(howItIs({ ...STUDIO, is_connected: false, last_seen_at: null })).toBe(
        'Not connected yet.',
    );
});

test('it finds the computer that was just connected', () => {
    expect(newComputer([3], [STUDIO])).toBeUndefined();
    expect(newComputer([3], [STUDIO, { ...STUDIO, id: 4 }])?.id).toBe(4);
});

test('the program is only kept once its checksum is right', () => {
    const steps = downloadCommand('linux', '0.3.0').split(' && ');

    expect(steps[1]).toContain('/v0.3.0/nanocrew-link-linux-$(uname -m)"');
    expect(steps[2]).toBe('sha256sum --check --ignore-missing nanocrew-link-checksums.txt');
    expect(steps.at(-1)).toStartWith('install ');
    expect(steps[0]).toStartWith('(cd ');
    expect(downloadCommand('macos', '0.3.0')).toContain('shasum -a 256');
});
