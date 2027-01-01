import { expect, test } from 'bun:test';

import {
    askedFor,
    asksMore,
    changes,
    currentRun,
    howItWent,
    isUnchecked,
    listEvents,
    newKey,
    onGithub,
    runMode,
    summarise,
    whatIsNext,
    whyRefused,
} from '@/lib/routines';
import { NEW_WHEN, switchTo } from '@/lib/schedules';
import type { Routine, RoutineRun } from '@/lib/types';

const run = (status: RoutineRun['status']): RoutineRun => ({
    id: 1,
    status,
    result: '',
    expired: false,
    reached_limit: false,
    quiet: false,
    skipped: false,
    check_said: null,
    started_at: '2027-01-08T08:00:00Z',
    webhook: false,
    github_event: null,
});

const routine: Routine = {
    id: 1,
    name: 'News',
    instruction: 'Go.',
    owner: null,
    unchecked: false,
    by_nano: false,
    on_behalf: null,
    when: [],
    only_when: [],
    check: null,
    wait_until: null,
    active: true,
    to_telegram: false,
    next_run_at: null,
    gave_up: false,
    over: false,
    has_webhook: false,
    has_github: false,
    webhook_id: null,
    webhook_version: 0,
    webhook_has_key: false,
    github_id: null,
    github_version: 0,
    github_has_key: false,
    github_events: [],
    waiting: 0,
    runs: [],
    skipped: [],
};

test('a routine is on the run that has not ended', () => {
    expect(currentRun({ ...routine, runs: [run('completed'), run('failed')] })).toBeUndefined();
    expect(currentRun({ ...routine, runs: [run('waiting'), run('failed')] })?.status).toBe(
        'waiting',
    );
});

test('the summary says what starts it', () => {
    expect(summarise(routine)).toBe('Only when you start it');
    expect(summarise({ ...routine, has_webhook: true })).toBe('Started by webhook');
    expect(summarise({ ...routine, has_webhook: true, has_github: true })).toBe(
        'Started by webhook or GitHub',
    );
    expect(
        summarise({
            ...routine,
            has_webhook: true,
            when: [switchTo('hourly', NEW_WHEN)],
        }),
    ).toBe('Every hour, or by webhook');
    expect(
        summarise({
            ...routine,
            when: [switchTo('hourly', NEW_WHEN), switchTo('interval', NEW_WHEN)],
        }),
    ).toBe('Every hour; Every hour');
    expect(summarise({ ...routine, gave_up: true, active: false })).toStartWith('Paused');
});

test('the summary of one that waits says until when', () => {
    const waits = { ...routine, wait_until: '2030-01-31T09:00' };

    expect(summarise({ ...waits, has_github: true })).toMatch(
        /^Waits until .*2030.*\. Started by GitHub$/,
    );
    expect(summarise({ ...waits, over: true })).toBe('Only when you start it');
    // Its time still comes, so it isn't paused.
    expect(summarise({ ...waits, gave_up: true })).toStartWith('Stopped looking');
});

test('what comes next is the run it is on, before anything else', () => {
    const next = { ...routine, next_run_at: '2027-01-08T08:00:00Z' };

    expect(whatIsNext({ ...next, runs: [run('waiting')], active: false }, 'UTC')).toBe(
        'Needs your OK',
    );
    expect(whatIsNext(next, 'UTC')).toStartWith('Next: ');
    expect(whatIsNext({ ...next, active: false }, 'UTC')).toBe('Paused');
    expect(whatIsNext({ ...next, active: false, over: true }, 'UTC')).toBe('Over');
    expect(whatIsNext(routine, 'UTC')).toBeUndefined();
});

test('a key is only shown while it works', () => {
    const made = { key: 'secret', version: 2 };
    const open = { id: 'a', version: 1, hasKey: true };

    // The answer may come before the page knows about the new key.
    expect(newKey(open, made)).toBe('secret');
    expect(newKey({ ...open, version: 2 }, made)).toBe('secret');
    expect(newKey({ ...open, version: 3 }, made)).toBeUndefined();
    expect(newKey({ ...open, version: 2, id: null }, made)).toBeUndefined();
    expect(newKey(open, null)).toBeUndefined();
});

test('what happened on GitHub is said in words', () => {
    expect(onGithub('pull_request')).toBe('GitHub pull request');
    expect(onGithub('issues')).toBe('GitHub issue');
    expect(onGithub('push')).toBe('GitHub push');
    expect(onGithub('workflow_run')).toBe('GitHub workflow run');
    expect(listEvents(['pull_request', 'push'])).toBe('pushes, pull requests');
    expect(listEvents(['workflow_run', 'pull_request_review'])).toBe('reviews, finished workflows');
});

test('a webhook says when calls are refused', () => {
    expect(whyRefused(routine, false)).toBeUndefined();
    expect(whyRefused({ ...routine, active: false }, false)).toContain('paused');
    expect(whyRefused({ ...routine, gave_up: true }, false)).toContain('failed');
    expect(whyRefused(routine, true)).toContain('archived');
});

test('only what changed is saved', () => {
    const before = {
        name: 'News',
        instruction: 'Go.',
        when: [NEW_WHEN],
        only_when: [],
        check: '',
        wait_until: '',
        to_telegram: false,
    };

    expect(changes(before, { ...before, when: [{ ...NEW_WHEN }] })).toEqual({});
    expect(changes(before, { ...before, name: 'Weather' })).toEqual({ name: 'Weather' });
    expect(changes(before, { ...before, only_when: ['', ' '] })).toEqual({});
    expect(changes(before, { ...before, only_when: ['urgent', ''] })).toEqual({
        only_when: ['urgent'],
    });
    expect(changes(before, { ...before, check: '  ' })).toEqual({});
    expect(changes(before, { ...before, check: 'ls' })).toEqual({ check: 'ls' });
    expect(changes({ ...before, wait_until: '2030-01-31T09:00' }, before)).toEqual({
        wait_until: '',
    });
    expect(changes(before, { ...before, to_telegram: true })).toEqual({ to_telegram: true });
    expect(changes(before, { ...before, when: [{ ...NEW_WHEN, time: '10:00' }] })).toEqual({
        when: [{ ...NEW_WHEN, time: '10:00' }],
    });
});

test('an unchecked routine explains the questions nobody answered', () => {
    const expired = { ...run('stopped'), expired: true };

    const asked = { ...routine, unchecked: true, runs: [run('completed'), expired] };

    expect(asksMore(asked, 'auto')).toBe(true);
    expect(asksMore(asked, 'ask')).toBe(false);
    expect(asksMore(asked, 'never')).toBe(false);
    expect(asksMore({ ...routine, unchecked: true, runs: [run('completed')] }, 'auto')).toBe(false);
    expect(asksMore({ ...routine, runs: [expired] }, 'auto')).toBe(false);
});

test('a routine says whose request it goes by', () => {
    expect(askedFor({ name: 'Pip', mode: 'ask' })).toContain(
        'Pip asked for this, so its runs ask you',
    );
    expect(askedFor({ name: 'Pip', mode: 'auto' })).toContain('a model checks');
    expect(askedFor({ name: 'Pip', mode: 'auto', by_mail: true })).toContain(
        'An email or text message led to',
    );
    expect(runMode('never', { on_behalf: { nano_id: 1, name: 'Pip', mode: 'ask' } })).toBe('ask');
    expect(runMode('auto', routine)).toBe('auto');
    expect(isUnchecked(routine)).toBe(false);
    expect(isUnchecked({ ...routine, on_behalf: { nano_id: 1, name: 'Pip', mode: 'never' } })).toBe(
        true,
    );
    expect(askedFor({ name: 'Pip', mode: 'never' })).toContain('a connection that Pip can’t');
});

test('a run says how it went', () => {
    expect(howItWent(run('completed'))).toBe('Done');
    expect(howItWent({ ...run('completed'), quiet: true })).toBe('Nothing to report');
    expect(howItWent({ ...run('completed'), quiet: true, skipped: true })).toBe(
        'Skipped, nothing new',
    );
    expect(howItWent({ ...run('completed'), reached_limit: true })).toBe('Got stuck');
    expect(howItWent({ ...run('failed'), reached_limit: true })).toBe('Failed');
});
