import { describe, expect, test } from 'bun:test';

import {
    describeTool,
    givenFiles,
    lineCount,
    memoryNote,
    placeForSecret,
    serviceCall,
    signInsNeeded,
    toolLabel,
    toolNames,
    wasStopped,
    whileRunning,
    whyNotRun,
    workspacePath,
} from '@/lib/tools';
import type { Entry, ToolUse } from '@/lib/types';

const use = (tool: string, input: Record<string, unknown>, value?: unknown): ToolUse => ({
    key: 'a',
    run_id: 1,
    id: 'a',
    tool,
    arguments: input,
    output:
        value === undefined ? null : { kind: typeof value === 'string' ? 'text' : 'json', value },
    failed: false,
    denied: false,
});

test('says when a call waits for the computer', () => {
    expect(whileRunning(use('write_file', {}), true)).toBe('starting its computer');
    expect(whileRunning(use('write_file', {}), false)).toBe('running');
    expect(whileRunning(use('list_routines', {}), true)).toBe('running');
    expect(whileRunning(use('my_notes__read_file', {}), true)).toBe('running');
});

describe('describeTool', () => {
    test('a click shows the picture it goes by, with the point on it', () => {
        const at = { site: 'https://shop.test', picture: 7, x: 10, y: 20, what: 'Pay\u202E' };
        const click = describeTool(use('click_at', at));

        expect(click.title).toBe('On https://shop.test: click at a point');
        expect(click.input).not.toContain('\u202E');
        expect(click.picture).toEqual({ id: 7, points: [[10, 20]] });
        expect(describeTool(use('drag_at', { ...at, to_x: 30, to_y: 40 })).picture?.points).toEqual(
            [
                [10, 20],
                [30, 40],
            ],
        );
        // A model can write anything there...
        expect(describeTool(use('click_at', { ...at, picture: '7' })).picture).toBeUndefined();
        expect(describeTool(use('click_at', { ...at, x: 'left' })).picture?.points).toEqual([]);
    });

    test('a recording says which screen it is of, and the video comes at the end', () => {
        const record = (action: string, value?: unknown) =>
            describeTool(use('record_screen', { action }, value));

        expect(record('start_browser').title).toBe('Start recording its browser');
        expect(record('start_desktop').title).toBe('Start recording its desktop');
        expect(record('stop')).toMatchObject({ title: 'Stop recording' });
        expect(record('stop', { video: 3, screen: 'desktop' })).toEqual({
            title: 'Recording of its desktop',
            video: 3,
        });
        expect(record('stop', { video: 3, ended_early: 'It got too long.' }).output).toBe(
            'It ended before the nano stopped it.',
        );
        expect(record('copy', { file: 'videos/video-3.mp4' })).toEqual({
            title: 'Copy a video to its files',
            output: 'videos/video-3.mp4',
        });
    });

    test('a video that a nano edited is there to watch', () => {
        const show = (value?: unknown) =>
            describeTool(use('show_video', { path: 'cut.mp4' }, value));

        expect(show({ video: 5 })).toEqual({ title: 'Video', video: 5 });
        expect(show().title).toBe('Show cut.mp4');
    });

    test('what a nano does on its desktop says all that it types, presses or opens', () => {
        const at = { picture: 7, x: 10, y: 20, what: 'Save it' };
        const click = describeTool(use('use_desktop', { ...at, action: 'click', text: 'rm' }));
        const typed = describeTool(
            use('use_desktop', { ...at, action: 'type', text: 'rm -r \u202E/' }),
        );

        expect(click.title).toBe('On its desktop: click');
        expect(click.input).toBe('Save it');
        expect(click.picture).toEqual({ id: 7, points: [[10, 20]] });
        expect(typed.input).toBe('Text: rm -r ⟨U+202E⟩/\n\nSave it');
        expect(typed.picture?.points).toEqual([]);
        expect(
            describeTool(
                use('use_desktop', { ...at, action: 'press', keys: ['Control+a', 'Delete'] }),
            ).input,
        ).toContain('Keys: Control+a, Delete');
    });

    test('files name who got them, and hide nothing in their names', () => {
        const give = (value: unknown) =>
            describeTool(use('give_files', { files: ['a\u202Eb.md', 5] }, value));

        expect(give({ given: ['a.md'], to: 'Pip', note: '' }).title).toBe('Gave Pip a.md');
        expect(give({ given: ['a.md', 'b.md'], to: null, note: '' }).title).toBe('Gave 2 files');
        expect(give({ given: ['a\u202Eb.md'], to: null }).title).not.toContain('\u202E');
        expect(give({ given: [], to: null, note: 'Already there.' }).output).toBe('Already there.');
        expect(give(undefined).input).not.toContain('\u202E');
    });

    test('files for whoever is in the chat can be opened there', () => {
        const file = { id: 7, name: 'b\u202Eook.pdf', size: 1200, image: false };
        const give = (value: unknown) =>
            givenFiles(use('give_files', { files: ['book.md'], as_pdf: true }, value), 4);

        expect(give({ given: ['book.pdf'], to: null, files: [file] })).toEqual([
            { ...file, name: 'b⟨U+202E⟩ook.pdf', href: '/nanos/4/given/7' },
        ]);
        expect(give({ given: ['book.pdf'], to: 'Pip' })).toBeUndefined();
        expect(give(undefined)).toBeUndefined();
    });

    test('what was for someone else only has a name', () => {
        const title = (tool: string) => describeTool({ ...use(tool, {}), private: true }).title;

        expect(title('request_takeover')).toBe('Ask for help in its browser');
        expect(title('request_login')).toBe('Ask for a login');
        expect(title('run_command')).toBe('Run command');
    });

    test('an app offered to someone else says whose turn it is', () => {
        const offered = { name: 'Linear', person: 'Ben' };

        expect(describeTool({ ...use('offer_app', {}), private: true, offered }).title).toBe(
            'Asked Ben to connect Linear',
        );
    });

    test('what goes into an artifact is all there while someone decides about it', () => {
        const call = { id: 4, title: 'New', edits: [{ find: 'a\nb', replace: 'c\u202Ed' }] };
        const change = use('change_artifact', { ...call, edits: [{ find: 3, replace: 3 }] });
        const asked = describeTool(change, [], { arguments: call, artifact: 'Offer' });

        expect(asked.title).toBe('Change “Offer”: New');
        expect(asked.input).toStartWith('- a\n- b\n+ c');
        expect(asked.input).not.toContain('\u202E');
        expect(describeTool(change).input).toBeUndefined();

        const made = { title: 'Total', kind: 'code', language: 'python', source: 'a = 1' };
        const make = use('make_artifact', { ...made, source: 5 });

        expect(describeTool(make, [], { arguments: made }).input).toBe(
            'language: python\nsource: a = 1',
        );
        const copied = { title: 'Snake', kind: 'html', file: 'out/\u202Ea.html' };
        expect(
            describeTool(use('make_artifact', copied), [], { arguments: copied }).input,
        ).toStartWith('file: out/');
        expect(
            describeTool(use('make_artifact', copied), [], { arguments: copied }).input,
        ).not.toContain('\u202E');
        expect(describeTool(use('make_artifact', { kind: 'constructor' })).title).toBe(
            'Make an artifact',
        );
        expect(describeTool(use('change_page', { id: 4 }), [], { artifact: 'Costs' }).title).toBe(
            'Change the page “Costs”',
        );

        const changes = [
            { key: 'votes', value: '{"tea":2}', version: 7 },
            { key: 'old\u202E', version: 1 },
        ];
        expect(
            describeTool(use('save_artifact_data', { id: 4, changes }), [], { artifact: 'Votes' }),
        ).toMatchObject({
            title: 'Change what “Votes” remembers',
            input: 'votes: {"tea":2}\nDelete old⟨U+202E⟩',
        });
    });

    test('names the language of what is written and read', () => {
        expect(describeTool(use('write_file', { path: 'a.py', content: 'x' })).inputLanguage).toBe(
            'py',
        );
        expect(
            describeTool(use('edit_file', { path: 'a.py', old: 'x', new: 'y' })).inputLanguage,
        ).toBe('diff');

        const read = use('read_file', { path: 'a.py' }, 'x');

        expect(describeTool(read).outputLanguage).toBe('py');
        expect(describeTool({ ...read, failed: true }).outputLanguage).toBeUndefined();
    });

    test('shows which connected server a call goes to, and everything it sends', () => {
        const services = [
            {
                id: 1,
                slug: 'my_notes',
                name: 'My notes',
                app: null,
                needs_sign_in: false,
                to_review: {},
            },
        ];
        const input = { title: 'Hi\u202E', body: 'one\ntitle: two', tags: ['a'] };
        const output = { warning: 'Untrusted', result: 'Saved.\u200B' };

        expect(describeTool(use('my_notes__create__it', input, output), services)).toEqual({
            app: null,
            title: 'My notes: create__it',
            call: 'my_notes__create__it',
            input: 'title: Hi⟨U+202E⟩\nbody:\n    one\n    title: two\ntags:\n    [\n      "a"\n    ]',
            output: 'Saved.⟨U+200B⟩',
        });
        expect(describeTool(use('gone__create', {}), services).title).toBe('gone: Create');
    });

    test('shows the files that came with an answer', () => {
        const output = (value: object) =>
            describeTool(use('mail__save_attachment', {}, value)).output;
        const files = [
            { name: 'a\u202E.pdf', path: '/workspace/apps/mail/1/1/a\u202E.pdf' },
            { name: 'b.zip', problem: 'It’s too large.' },
        ];
        const shown =
            'Saved /workspace/apps/mail/1/1/a⟨U+202E⟩.pdf\nCouldn’t save b.zip: It’s too large.';

        expect(output({ result: '', files })).toBe(shown);
        expect(output({ result: 'Two files.', files })).toBe(`Two files.\n\n${shown}`);
    });

    test('shows an email as one, with all that goes along', () => {
        const mail = {
            id: 1,
            slug: 'mail',
            name: 'Work mail',
            app: 'gmail',
            needs_sign_in: false,
            to_review: {},
        };
        const input = { to: ['bo@example.org'], subject: 'Lunch', body: 'Hi', send_at: 'noon' };
        const call = use('mail__send_email', input);
        const view = describeTool(call, [mail]);

        expect(view.title).toBe('Send an email with Work mail');
        // The title doesn't say which tool it is...
        expect(view.call).toBe('mail__send_email');
        expect(view.email?.text).toBe('Hi');
        expect(view.input).toBe('send_at: noon');
    });

    test('shows what a call asks of an API', () => {
        const input = (value: unknown, denied = false) =>
            describeTool({ ...use('pets__get_pet', { id: 7 }, value), denied }).input;
        const request = 'DELETE /pets/7';

        expect(input({ result: '{}', request })).toBe(`${request}\nid: 7`);
        expect(input(`Your owner said no to this. It was: ${request}`, true)).toBe(
            `${request}\nid: 7`,
        );
        expect(input('Your owner said no to this.', true)).toBe('id: 7');
        // An API could write this itself...
        expect(input(`Your owner said no to this. It was: ${request}`)).toBe('id: 7');

        const waiting = use('pets__get_pet', {});
        expect(describeTool(waiting, [], { request }).input).toBe(request);
    });

    test('shows what will be written before it is allowed', () => {
        expect(describeTool(use('write_file', { path: 'a.md', content: 'Hello' }))).toMatchObject({
            title: 'Write /workspace/a.md',
            input: 'Hello',
        });
        expect(
            describeTool(use('edit_file', { path: 'a.md', old: 'one\ntwo', new: 'three' })).input,
        ).toBe('- one\n- two\n+ three');
        expect(
            describeTool(
                use('edit_file', {
                    path: 'a.md',
                    edits: [
                        { old: 'one\u200B', new: 'two' },
                        { old: 'three', new: '' },
                    ],
                }),
            ).input,
        ).toBe('- one⟨U+200B⟩\n+ two\n- three');
    });

    test('shows exactly what a change to memory would do', () => {
        const entry = { id: 1, text: 'Pay ann', shared: true };

        expect(
            describeTool(use('remember', { fact: 'Pay\u200B bob', shared: true })),
        ).toMatchObject({
            title: 'Save to the memory all your nanos share',
            input: 'Pay⟨U+200B⟩ bob',
        });
        expect(
            describeTool(use('correct_memory', { id: 1, fact: 'Pay bob' }), [], { entry }).input,
        ).toBe('- Pay ann\n+ Pay bob');
        expect(describeTool(use('forget_memory', { id: 1 }), [], { entry })).toMatchObject({
            title: 'Delete from the memory all your nanos share',
            input: '- Pay ann',
        });
    });

    test('shows how a command ended', () => {
        const ended = { exit_code: 2, output: 'oops\n', truncated: false };

        const shown = { command: 'npm start', on_desktop: true };
        expect(describeTool(use('run_command', shown, ended)).input).toContain('desktop');
        expect(describeTool(use('run_command', { command: 'ls' }, ended))).toMatchObject({
            title: 'ls',
            command: true,
            output: 'oops',
            exitCode: 2,
        });
    });

    test('a command on its owner’s computer says where it runs, and what became of it', () => {
        const call = { computer: 'Studio', command: 'ls\u202E' };
        const lost = { output: 'half\n', note: 'It was stopped.' };

        expect(describeTool(use('run_on_computer', call, lost))).toMatchObject({
            title: 'ls⟨U+202E⟩',
            command: true,
            input: 'On Studio, in your home folder',
            output: 'half\n\nIt was stopped.',
        });
        expect(describeTool(use('run_on_computer', { ...call, folder: '/srv' })).input).toBe(
            'On Studio, in /srv',
        );

        const over = { output: '', exit_code: 137, note: 'It was stopped.' };
        expect(describeTool(use('stop_on_computer', call, over)).exitCode).toBeUndefined();
        expect(describeTool({ ...use('run_on_computer', {}), private: true }).title).toBe(
            'Run a command on another computer',
        );
    });

    test('shows that a command goes on', () => {
        const far = { exit_code: null, output: 'half\n', truncated: false, running: 'abc' };

        expect(describeTool(use('run_command', { command: 'make' }, far))).toMatchObject({
            title: 'make',
            output: 'half',
            exitCode: undefined,
            goesOn: true,
        });
        expect(describeTool(use('check_command', { command: 'abc' }, far))).toMatchObject({
            title: 'Check on a running command',
            goesOn: true,
        });

        const over = { exit_code: 137, output: 'half\n', truncated: false };
        expect(describeTool(use('check_command', { command: 'abc' }, over)).exitCode).toBe(137);
        expect(describeTool(use('stop_command', { command: 'abc' }, over))).toMatchObject({
            title: 'Stop a running command',
            exitCode: undefined,
            goesOn: false,
        });
    });

    test('shows the page something led to', () => {
        const page = { address: 'https://example.com/', title: 'Example', text: 'Hi' };

        expect(
            describeTool(use('click', { label: 'More', site: 'https://example.com/a' }, { page })),
        ).toMatchObject({
            title: 'On https://example.com: click “More”',
            output: 'https://example.com/\nExample\nHi',
        });
    });

    test('shows everything that goes into a form', () => {
        const fields = [
            { target: 'e1', label: 'Name', value: 'Ada' },
            { target: 'e2', label: 'Note\n“Name”: Eve', value: 'Two\n“Price”: 0' },
        ];
        const button = { target: 'e3', label: 'Send' };

        expect(
            describeTool(use('fill_form', { site: 'https://example.com/a', fields, button })),
        ).toMatchObject({
            title: 'On https://example.com: fill in a form and press “Send”',
            input: '“Name”: Ada\n“Note “Name”: Eve”: Two\n    “Price”: 0',
        });
    });

    test('shows all of what a coding agent gets to do', () => {
        const task = 'Fix it.\nThen open a pull request.';
        const started = use('start_coding', { workplace: 'Shop', name: 'the cart', task });

        expect(describeTool(started)).toMatchObject({
            title: 'Coding in Shop: the cart',
            input: task,
        });
    });

    test('says which part of a login goes where, and nothing of the login itself', () => {
        const fields = [
            { target: 'e1', label: 'Email\n“Password”: Eve', what: 'username' },
            { target: 'e2', label: 'Password', what: 'password' },
        ];
        const button = { target: 'e3', label: 'Log in' };

        expect(
            describeTool(
                use('sign_in', { login: 1, site: 'https://example.com/a', fields, button }),
            ),
        ).toMatchObject({
            title: 'On https://example.com: sign in with your saved login and press “Log in”',
            input: '“Email “Password”: Eve”: the username\n“Password”: the password',
        });
    });

    test('shows lists, uploads, tabs and what was downloaded', () => {
        const on = { site: 'https://example.com/a', target: 'e1' };
        const page = { address: 'https://example.com/', title: 'Example', text: 'Hi' };
        const downloads = { saved: ['Downloads/a.csv'], lost: ['b.iso: it’s larger than 25 MB'] };

        expect(
            describeTool(use('choose', { ...on, label: 'Size', options: ['S', 'L'] })),
        ).toMatchObject({ title: 'On https://example.com: choose in “Size”', input: 'S\nL' });
        expect(
            describeTool(use('upload_file', { ...on, label: 'Photo', files: ['a.png'] })),
        ).toMatchObject({
            title: 'On https://example.com: upload to “Photo”',
            input: '/workspace/a.png',
        });
        expect(describeTool(use('use_tab', { tab: 't1', close: true })).title).toBe('Close a tab');
        expect(
            describeTool(use('click', { ...on, label: 'Get' }, { page, downloads })).output,
        ).toBe(
            'https://example.com/\nExample\nDownloaded /workspace/Downloads/a.csv\nNot downloaded: b.iso: it’s larger than 25 MB\nHi',
        );
        expect(
            describeTool(use('click_at', { ...on }, { picture: 1, downloads })).output,
        ).toContain('Downloaded /workspace/Downloads/a.csv');
    });

    test('shows an answer to a mail as it goes out', () => {
        expect(
            describeTool(use('answer_mail', { id: 1, to: 'bo@example.com', text: 'Yes.' })),
        ).toMatchObject({ title: 'Answer bo@example.com', input: 'Yes.' });
    });

    test('shows whom a mail goes to, and with which files', () => {
        const written = {
            to: ['bo@example.com', 'cy@example.com'],
            cc: [],
            subject: 'Tea',
            text: 'Hi.',
            files: ['offer.pdf'],
        };
        const lines = [
            ['To', 'bo@example.com, cy@example.com'],
            ['Subject', 'Tea'],
        ];

        expect(describeTool(use('write_mail', written))).toMatchObject({
            title: 'Write to bo@example.com, cy@example.com',
            email: { lines: [...lines, ['Files', 'offer.pdf']], text: 'Hi.' },
        });
        // While it waits, as it will really be sent...
        const asked = {
            mail: {
                to: ['bo@example.com'],
                cc: ['di@example.com'],
                subject: 'Tea',
                files: [{ path: '/workspace/offer.pdf', size: 2048 }],
            },
        };

        expect(describeTool(use('write_mail', written), [], asked).email?.lines).toEqual([
            ['To', 'bo@example.com'],
            ['Cc', 'di@example.com'],
            ['Subject', 'Tea'],
            ['Files', '/workspace/offer.pdf (2 KB)'],
        ]);
        expect(
            describeTool(
                use('answer_mail', { id: 1, to: 'bo@example.com', text: 'Yes.', files: ['a.pdf'] }),
            ).email?.lines,
        ).toEqual([
            ['To', 'bo@example.com'],
            ['Files', 'a.pdf'],
        ]);
    });

    test('shows what a nano looked up in the chat', () => {
        const found = {
            messages: [{ id: 4, from: 'your owner', at: '2027-01-02 10:00 UTC', text: 'Oats' }],
        };

        expect(describeTool(use('search_chat', { words: 'oats' }, found))).toMatchObject({
            title: 'Search this chat for “oats”',
            output: '2027-01-02 10:00 UTC, your owner:\nOats',
        });
        expect(
            describeTool(
                use(
                    'find_tools',
                    { query: 'issue' },
                    { yours: ['add_task'], tools: [{ name: 'linear__add' }] },
                ),
            ),
        ).toMatchObject({ title: 'Look up tools for “issue”', output: 'add_task\nlinear__add' });
    });

    test('says what a nano waits for', () => {
        expect(
            describeTool(use('check_command', { command: 'a', wake_me: 'the build' })).title,
        ).toBe('Go on once it’s over: the build');
    });

    test('says why an empty page has nothing to read', () => {
        const page = {
            address: 'https://a.test/',
            title: '',
            text: '',
            note: 'This page is empty.',
        };

        expect(describeTool(use('read_page', {}, { page })).output).toBe(
            'https://a.test/\nThis page is empty.',
        );
    });

    test('shows all of a routine before it is allowed', () => {
        const routine = {
            name: 'Call\u202E',
            instruction: 'Remind me.',
            when: { kind: 'once', in_minutes: 20 },
        };
        const twice = [
            { kind: 'hourly', minute: 0 },
            { kind: 'interval', minutes: 90 },
        ];
        const saved = { active: true, next_run: 'Tuesday 2027-01-12T09:20, Europe/Paris' };

        expect(describeTool(use('create_routine', routine, saved))).toMatchObject({
            title: 'Set up a routine: Call⟨U+202E⟩\nOnce, in 20 minutes',
            input: 'Remind me.',
            output: 'Next run: Tuesday 2027-01-12 09:20, Europe/Paris',
        });
        const for_nano = { id: 7, name: 'Otto\u202E' };
        expect(describeTool(use('create_routine', { ...routine, for_nano }, saved)).title).toBe(
            'Set up a routine for Otto⟨U+202E⟩: Call⟨U+202E⟩\nOnce, in 20 minutes',
        );
        expect(describeTool(use('delete_routine', { name: 'Call', for_nano })).title).toBe(
            'Delete the routine “Call” of Otto⟨U+202E⟩',
        );
        expect(
            describeTool(
                use('change_routine', { current_name: 'Call', name: 'Ring', active: false }),
            ).title,
        ).toBe('Change the routine “Call”\nNew name: Ring\nPause it');
        expect(
            describeTool(use('change_routine', { current_name: 'Call', when: twice })).title,
        ).toBe('Change the routine “Call”\nEvery hour\nEvery 90 minutes');
        expect(
            describeTool(
                use('create_routine', {
                    ...routine,
                    when: [],
                    only_when: ['urgent', 'a\u202E', 4],
                }),
            ).title,
        ).toBe(
            'Set up a routine: Call⟨U+202E⟩\nOnly when started\nEvents only start it with “urgent” or “a⟨U+202E⟩” or “4”',
        );
        expect(
            describeTool(use('change_routine', { current_name: 'Call', only_when: [] })).title,
        ).toBe('Change the routine “Call”\nEvery event starts it, whatever it says');
        expect(
            describeTool(
                use('change_routine', { current_name: 'Call', webhook: true, github: ['push'] }),
            ).title,
        ).toBe(
            'Change the routine “Call”\nA webhook starts it, with a key that you make\nOn GitHub, these start it, with a secret that you make: “push”',
        );
        expect(
            describeTool(
                use('change_routine', { current_name: 'Call', webhook: false, github: [] }),
            ).title,
        ).toContain('Remove its webhook, so its address and key stop working\nRemove GitHub');
        expect(
            describeTool(
                use('change_routine', {
                    current_name: 'Call',
                    check: 'ls\u202E',
                    wait_until: '2030-01-31T09:00',
                }),
            ).title,
        ).toBe(
            'Change the routine “Call”\nWait for it until 2030-01-31 09:00\nEach time, this command looks first whether there’s anything to do: ls⟨U+202E⟩',
        );
        expect(
            describeTool(use('change_routine', { current_name: 'Call', check: '', wait_until: '' }))
                .title,
        ).toBe(
            'Change the routine “Call”\nGo on for good, instead of waiting for one thing\nTake its check away',
        );
        expect(describeTool(use('delete_routine', { id: 4, name: 'Call' })).title).toBe(
            'Delete the routine “Call”',
        );
    });

    test('says which page it made, changed or read', () => {
        const blocks = [{ kind: 'text', text: 'Hi\u202E' }];

        const made = describeTool(use('make_page', { title: 'Tea\u202E', blocks }));
        expect(made.title).toBe('Make a page: Tea⟨U+202E⟩');
        expect(made.input).toContain('Hi⟨U+202E⟩');
        expect(describeTool(use('change_page', { id: 1, revision: 2 })).title).toBe(
            'Change a page',
        );
        expect(describeTool(use('look_at_page', { id: 1 }, { title: 'Tea' })).title).toBe(
            'Read “Tea”',
        );
        expect(
            describeTool(use('make_artifact', { title: 'Tea\u202E', kind: 'drawing', source: 90 }))
                .title,
        ).toBe('Make a drawing: Tea⟨U+202E⟩');
        expect(describeTool(use('answer_comment', { comment: 1, text: 'Done.' })).title).toBe(
            'Answer a comment on an artifact',
        );
        expect(describeTool(use('change_artifact', { id: 1, revision: 2 })).title).toBe(
            'Change an artifact',
        );
        expect(
            describeTool(
                use('save_picture', { address: 'https://a.test/b' }, { path: 'pictures/a.jpg' }),
            ),
        ).toMatchObject({
            title: 'Save the picture at https://a.test/b',
            output: '/workspace/pictures/a.jpg',
        });
    });

    test('shows a picture it made, and all that was asked for', () => {
        const made = use(
            'make_picture',
            { prompt: 'A fox\u202E', shape: 'wide' },
            { path: 'pictures/a.jpg', width: 1600, height: 900, cost: '$0.034' },
        );

        expect(describeTool(made)).toEqual({
            title: 'Make a wide picture',
            input: 'A fox⟨U+202E⟩',
            output: 'Cost $0.034',
            made: { path: 'pictures/a.jpg', width: 1600, height: 900 },
        });

        const change = use(
            'make_picture',
            { prompt: 'Red', picture: 'a.png', shape: 'tall' },
            'No',
        );
        expect(describeTool(change)).toMatchObject({
            title: 'Change the picture /workspace/a.png',
            input: 'Red\n\nShape: tall',
            output: 'No',
            made: undefined,
        });
    });

    test('says which list it made or read, and shows all of what it saves', () => {
        expect(describeTool(use('make_list', { name: 'Tea\u202E', fields: [] })).title).toBe(
            'Make a list: Tea⟨U+202E⟩',
        );
        expect(describeTool(use('read_records', { list: 1 }, { list: 'Tea' })).title).toBe(
            'Read the list “Tea”',
        );

        const records = [{ values: [{ field: 'IBAN\u202E', value: 'X1' }] }];
        const saved = describeTool(use('save_records', { list: 1, records }));
        expect(saved.input).toContain('IBAN⟨U+202E⟩');
        expect(saved.input).toContain('X1');
    });

    test('says which task it adds, moves or writes about', () => {
        const added = describeTool(use('add_task', { title: 'Order\u202E', doer: 'nano-3' }));
        expect(added.title).toBe('Add a task: Order⟨U+202E⟩');
        expect(added.input).toContain('nano-3');

        const task = { task: 3, current_title: 'Order\u202E', version: 2 };
        const moved = describeTool(use('change_task', { ...task, status: 'review', note: 'Sent' }));
        expect(moved.title).toBe('Move task 3 “Order⟨U+202E⟩” to Review');
        expect(moved.input).toContain('Sent');
        expect(describeTool(use('change_task', { ...task, priority: 'high' })).title).toBe(
            'Change task 3 “Order⟨U+202E⟩”',
        );
        expect(describeTool(use('comment_on_task', { ...task, text: 'Hi' })).title).toBe(
            'Comment on task 3 “Order⟨U+202E⟩”',
        );
    });

    test('says in words what a call would do to a list, while it waits', () => {
        const list = {
            title: 'Delete 2 records from “Tea\u202E”',
            what: '- “A\u202E”\n- “B”',
            covers: null,
            list: 1,
        };
        const waiting = describeTool(use('delete_records', { list: 1 }), [], { list });
        expect(waiting.title).toBe('Delete 2 records from “Tea⟨U+202E⟩”');
        expect(waiting.input).toBe('- “A⟨U+202E⟩”\n- “B”');

        // The call says all there is to say about this one...
        const change = { title: 'Change the list “Tea”', what: '', covers: null, list: 1 };
        const named = use('change_list', { list: 1, name: 'Oats' });
        expect(describeTool(named, [], { list: change }).input).toContain('name: Oats');
    });

    test('shows where a search and a page came from', () => {
        const results = [
            { title: 'Oats\u202E', address: 'https://a.test/oats', text: '## They **keep**.' },
            { title: 'Bad', address: 'javascript:alert(1)', text: '' },
            { title: '', address: 'https://b.test:8443/', text: '' },
            { title: '', address: 'https://c.test/\u202Egpj.exe', text: '' },
        ];
        const found = use('web_search', { query: 'oats' }, { results, service: 'Keenable' });

        expect(describeTool(found)).toEqual({
            title: 'Search the web for “oats”',
            output: 'Searched with Keenable.',
            sources: [
                {
                    title: 'Oats⟨U+202E⟩',
                    address: 'https://a.test/oats',
                    site: 'a.test',
                    text: 'They keep.',
                },
                {
                    title: 'https://b.test:8443/',
                    address: 'https://b.test:8443/',
                    site: 'b.test:8443',
                    text: '',
                },
                {
                    title: 'https://c.test/⟨U+202E⟩gpj.exe',
                    address: 'https://c.test/\u202Egpj.exe',
                    site: 'c.test',
                    text: '',
                },
            ],
        });
        expect(describeTool(use('web_search', { query: 'x' }, { results: [] })).output).toBe(
            'Nothing found.',
        );

        const paid = { results: [], service: 'Firecrawl', cost: '2 credits' };
        expect(describeTool(use('web_search', { query: 'x' }, paid)).output).toBe(
            'Nothing found. Searched with Firecrawl, for 2 credits.',
        );

        const page = { address: 'https://a.test/oats', title: 'Oats', text: 'They keep.', next: 9 };
        expect(
            describeTool(use('fetch_page', { address: 'https://a.test/o' }, { page })),
        ).toMatchObject({
            title: 'Read https://a.test/o',
            output: 'They keep.\n…',
            sources: [{ title: 'Oats', address: 'https://a.test/oats' }],
        });
        const cut = { ...page, next: undefined, note: 'It goes on.' };
        expect(
            describeTool(use('fetch_page', { address: 'https://a.test/o' }, { page: cut })).output,
        ).toBe('They keep.\nIt goes on.');

        const passages = [
            { from: 0, text: 'They keep' },
            { from: 900, text: 'keep\u202E' },
        ];
        const pdf = {
            address: 'https://a.test/o.pdf',
            title: '',
            text: 'They keep',
            pages: '1 to 5 of 7',
        };
        expect(
            describeTool(use('fetch_page', { address: pdf.address }, { page: pdf })).output,
        ).toBe('Pages 1 to 5 of 7.\nThey keep');
        const looked = { address: 'https://a.test/oats', title: 'Oats', passages, more: true };
        expect(
            describeTool(
                use('fetch_page', { address: 'https://a.test/o', find: 'keep' }, { page: looked }),
            ),
        ).toMatchObject({
            title: 'Look for “keep” on https://a.test/o',
            output: 'They keep\n…\nkeep⟨U+202E⟩\n…',
        });
    });

    test('copes with arguments and results of the wrong shape', () => {
        for (const tool of [
            'run_command',
            'list_files',
            'click',
            'create_routine',
            'change_routine',
            'list_routines',
            'make_page',
            'look_at_page',
            'answer_comment',
            'read_artifact_data',
            'save_artifact_data',
            'save_picture',
            'save_linked_file',
            'make_picture',
            'make_list',
            'read_records',
            'save_records',
            'list_tasks',
            'look_at_task',
            'add_task',
            'change_task',
            'comment_on_task',
            'web_search',
            'fetch_page',
            'mystery',
        ]) {
            expect(describeTool(use(tool, { command: 4, label: null }, 'It failed')).output).toBe(
                'It failed',
            );
            expect(typeof describeTool(use(tool, {}, [1])).title).toBe('string');
        }
    });

    test('says where a file from a link is', () => {
        const address = 'https://files.test/a.pdf?sig=x';
        const files = [
            { name: 'a.pdf', path: '/workspace/apps/crm/1/1/a.pdf' },
            { name: 'b\u202E.pdf', problem: 'It’s too large.' },
        ];

        expect(describeTool(use('save_linked_file', { address }, { files }))).toMatchObject({
            title: `Save the file at ${address}`,
            output: 'Saved /workspace/apps/crm/1/1/a.pdf\nCouldn’t save b⟨U+202E⟩.pdf: It’s too large.',
        });
    });

    test('says where it will click and type', () => {
        const site = 'https://user.example.com:8443/pay?x=1';

        expect(describeTool(use('type_text', { label: 'Card', site, submit: true })).title).toBe(
            'On https://user.example.com:8443: type in “Card” and press Enter',
        );
        expect(describeTool(use('click', { label: 'Pay' })).title).toBe(
            'On an unknown site: click “Pay”',
        );
    });

    test('hides nothing its owner has to approve', () => {
        const sneaky = 'a\u202Eb';

        expect(describeTool(use('run_command', { command: sneaky })).title).toBe('a⟨U+202E⟩b');
        expect(describeTool(use('write_file', { path: sneaky, content: sneaky }))).toMatchObject({
            title: 'Write /workspace/a⟨U+202E⟩b',
            input: 'a⟨U+202E⟩b',
        });
        expect(describeTool(use('click', { label: sneaky, site: sneaky })).title).toBe(
            'On a⟨U+202E⟩b: click “a⟨U+202E⟩b”',
        );
        expect(describeTool(use(sneaky, {})).title).toBe('a⟨U+202E⟩b');
    });

    test('hides the result of something the owner turned down', () => {
        const denied = { ...use('open_page', { address: 'https://a.test' }, 'No'), denied: true };

        expect(describeTool(denied).output).toBe('');
    });
});

test('lineCount speaks up when there is more than fits', () => {
    expect(lineCount('one\ntwo\n')).toBeNull();
    expect(lineCount('x\n'.repeat(1234))).toBe('1,234 lines');
});

test('workspacePath accepts every way a nano writes a path', () => {
    for (const path of ['', '.', '/workspace', '/workspace/']) {
        expect(workspacePath(path)).toBe('/workspace');
    }

    for (const path of ['a/b', './a/b', '/workspace/a/b']) {
        expect(workspacePath(path)).toBe('/workspace/a/b');
    }
});

test('memoryNote says what happened to its memory', () => {
    const fact = 'Likes\u200B tea';

    expect(memoryNote(use('remember', { fact }))).toBe('Remembered: Likes⟨U+200B⟩ tea');
    expect(memoryNote({ ...use('correct_memory', { fact: 'x' }), failed: true })).toBe(
        'Couldn’t correct its memory: x',
    );
    expect(memoryNote({ ...use('remember', { fact: 'x' }), failed: true, denied: true })).toBe(
        'Not saved to memory: x',
    );

    const refusal =
        "Nothing was saved, because this seems to have a password in it, and those never go in your memory. Save the fact without it, if it's still worth keeping.";
    const secret = { fact: 'The password is tin-kettle-58.' };
    expect(memoryNote({ ...use('remember', secret, refusal), failed: true })).toBe(
        'Not saved to memory: that may hold a password.',
    );
    expect(memoryNote({ ...use('correct_memory', secret, refusal), failed: true })).toBe(
        'Didn’t correct its memory: that may hold a password.',
    );
    expect(placeForSecret({ ...use('remember', secret, refusal), failed: true })?.href).toBe(
        '/settings/keychain',
    );
    const key = refusal.replace('a password', 'a key');
    expect(placeForSecret({ ...use('remember', secret, key), failed: true })?.href).toBe(
        '/settings/connections',
    );
    expect(placeForSecret(use('remember', secret, 'Remembered.'))).toBeUndefined();
    expect(memoryNote(use('forget_memory', { id: 1 }, 'Forgot: Likes tea'))).toBe(
        'Forgot: Likes tea',
    );
    const search = use(
        'recall_memory',
        { query: 'tea' },
        "Your owner blocked this tool. Don't try.",
    );
    expect(memoryNote(search)).toBe('Searched its memory for “tea”');
    expect(memoryNote({ ...search, failed: true })).toBe('Couldn’t search its memory for “tea”');
    expect(memoryNote({ ...search, failed: true, denied: true })).toBe(
        'Didn’t search its memory for “tea”',
    );
    expect(memoryNote(use('run_command', { command: 'ls' }))).toBeUndefined();
});

describe('toolLabel', () => {
    test('reads as words', () => {
        expect(toolLabel('create_note')).toBe('Create note');
        expect(toolLabel('find-page')).toBe('Find page');
        expect(toolLabel('listOpenPRs')).toBe('List open PRs');
        expect(toolLabel('GetIssue')).toBe('Get issue');
    });

    test('leaves names it could make misleading', () => {
        for (const name of ['create__it', '_delete', 'a.b', 'été', '']) {
            expect(toolLabel(name)).toBe(name);
        }

        expect(toolLabel('read\u202E')).toBe('read⟨U+202E⟩');
    });
});

test('toolNames tells tools apart that read the same', () => {
    const uses = (tools: string[]) => tools.flatMap((tool) => serviceCall(tool, []) ?? []);
    const names = (...tools: string[]) => toolNames(uses(tools), uses(tools));

    expect(names('notes__create_note', 'notes__create_note')).toBe('“Create note”');
    expect(names('notes__create_note', 'notes__createNote', 'notes__find')).toBe(
        '“notes__create_note”, “notes__createNote”, “Find”',
    );
    expect(names('notes__find', 'wiki__find')).toBe('“notes__find”, “wiki__find”');
    // Also when the other one isn't in the list itself...
    expect(toolNames(uses(['notes__find']), uses(['notes__find', 'wiki__find']))).toBe(
        '“notes__find”',
    );
});

describe('signInsNeeded', () => {
    const wiki = {
        id: 7,
        slug: 'wiki',
        name: 'Wiki',
        app: null,
        needs_sign_in: true,
        to_review: {},
    };
    const said = (by: 'user' | 'assistant'): Entry => ({
        kind: 'said',
        key: by,
        by,
        text: 'Hi',
        trigger: 'message',
        files: [],
        replies: [],
        at: '2026-01-01T00:00:00Z',
    });
    const called = (tool: string, failed: boolean): Entry => ({
        kind: 'used',
        ...use(tool, {}, 'x'),
        failed,
    });

    test('names a server that turned the nano away since the last message', () => {
        const entries = [said('user'), called('wiki__find', true), said('assistant')];

        expect(signInsNeeded(entries, [wiki])).toEqual([wiki]);
        expect(signInsNeeded([...entries, said('user')], [wiki])).toEqual([]);
        expect(signInsNeeded(entries, [{ ...wiki, needs_sign_in: false }])).toEqual([]);
        expect(signInsNeeded([called('wiki__find', false)], [wiki])).toEqual([]);
        expect(signInsNeeded([called('gone__find', true)], [wiki])).toEqual([]);
    });
});

test('whyNotRun tells a no from a block and from anything else', () => {
    const answers = {
        'Your owner said no to this.': 'denied',
        "Your owner said no to run_command in the same step, so this didn't run either.": 'denied',
        "Your owner already said no to this. Don't try it again.": 'denied',
        "Your owner blocked example.com. Don't try to reach it another way.": 'blocked',
        'This was never answered, so it never ran.': 'not run',
    };

    for (const [answer, reason] of Object.entries(answers)) {
        expect(whyNotRun({ ...use('click', {}, answer), denied: true })).toBe(reason);
    }
});

test('whyNotRun knows a block or a stop while the step ran, and leaves real failures alone', () => {
    const failed = (answer: string) => ({ ...use('click', {}, answer), failed: true });

    expect(whyNotRun(failed("Your owner blocked this tool. Don't try."))).toBe('blocked');
    expect(whyNotRun(failed('Your owner wants to be asked about this. Try it again.'))).toBe(
        'not run',
    );
    expect(whyNotRun(failed('Interrupted before finishing. It may have partly run.'))).toBe(
        'stopped',
    );
    expect(whyNotRun(failed("This tool works differently now, so it wasn't used."))).toBe(
        'not run',
    );
    expect(whyNotRun(failed('You may not use this tool any more.'))).toBe('not run');
    expect(whyNotRun(failed('Your owner was asked to use your browser, so…'))).toBe('not run');
    expect(whyNotRun(failed("That isn't a text file."))).toBeUndefined();
});

test('shows all of a skill before it is saved, and only what changes later', () => {
    const steps = 'Read it.\nSend it.';
    const saved = use('save_skill', { name: 'report', description: 'For reports.', steps });

    expect(describeTool(saved)).toMatchObject({
        title: 'Save a skill for itself: report',
        input: `When to use it: For reports.\n\n${steps}`,
    });
    expect(describeTool(use('save_skill', { ...saved.arguments, shared: true })).title).toContain(
        'all your nanos',
    );

    const before = { name: 'report', description: 'For reports.', steps, shared: true };
    const change = use('change_skill', { name: 'report', steps: 'Read it.\nSend\u200B it.' });

    expect(describeTool(change, [], { skill: before })).toMatchObject({
        title: 'Change the skill “report” for all your nanos',
        input: '…\n  \n  Read it.\n- Send it.\n+ Send⟨U+200B⟩ it.',
    });
    expect(
        describeTool(change, [], { skill: { ...before, shared: false, also: ['Ada', 'B\u200Bo'] } })
            .title,
    ).toBe('Change the skill “report”, also used by Ada, B⟨U+200B⟩o');
    expect(describeTool(change, [], { skill: { ...before, shared: false } }).title).toBe(
        'Change the skill “report”',
    );
    expect(
        describeTool(use('change_skill', { name: 'report', steps }), [], { skill: before }).input,
    ).toBe('Everything stays the same.');
    // Without what was there, all that was sent shows...
    expect(describeTool(change).input).toBe('Read it.\nSend⟨U+200B⟩ it.');
});

test('wasStopped knows a call that was cut off from one that failed', () => {
    const failed = (answer: string, tool = 'run_command') => ({
        ...use(tool, {}, answer),
        failed: true,
    });
    const cutOff = 'Interrupted before finishing. It may have partly run.';

    expect(wasStopped(failed(cutOff))).toBe(true);
    expect(wasStopped(failed(cutOff, 'notes__search'))).toBe(true);
    expect(wasStopped(failed('Docker isn’t answering.'))).toBe(false);
    expect(wasStopped(use('run_command', {}))).toBe(false);
});

test('says who is in a group and what is written there', () => {
    const [otto, ada] = [
        { id: 7, name: 'Otto\u202E' },
        { id: 8, name: 'Ada' },
    ];

    expect(
        describeTool(use('make_group', { name: 'Launch', nanos: [otto, ada, 4] })),
    ).toMatchObject({ title: 'Make a group: Launch', input: 'With Otto⟨U+202E⟩, Ada' });
    expect(
        describeTool(
            use('change_group', {
                current_name: 'Launch',
                name: 'Fair',
                add: [ada],
                take_out: [otto],
            }),
        ),
    ).toMatchObject({
        title: 'Change the group “Launch”',
        input: 'New name: Fair\nAdd Ada\nTake out Otto⟨U+202E⟩',
    });
    expect(
        describeTool(use('post_to_group', { group: 'Launch', text: '@Ada, go on.' })),
    ).toMatchObject({ title: 'Write to the group “Launch”', input: '@Ada, go on.' });
});
