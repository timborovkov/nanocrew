import { expect, test } from 'bun:test';

import { choicesOf, commandIn } from '@/lib/commands';

const command = (name: string) => ({ name, description: '', run: () => {} });
const skill = (name: string) => ({ name, description: '' });

test('only a whole message is a command', () => {
    const choices = choicesOf([skill('report')], [command('stop')]);

    expect(commandIn('/stop', choices)?.name).toBe('stop');
    expect(commandIn(' /Stop ', choices)?.name).toBe('stop');

    for (const text of ['', '/', 'stop', '/stop the server', '/stopped', '/report', '@Pip /stop']) {
        expect(commandIn(text, choices)).toBeUndefined();
    }
});

test('a skill keeps its name when a command has the same', () => {
    const choices = choicesOf([skill('stop')], [command('memory'), command('stop')]);

    expect(choices.map(({ name }) => name)).toEqual(['stop', 'memory']);
    expect(commandIn('/stop', choices)).toBeUndefined();
});
