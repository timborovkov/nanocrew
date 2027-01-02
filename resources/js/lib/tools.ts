import { newWorkplace, workplaceChanges } from '@/lib/coding';
import { emailOf } from '@/lib/emails';
import type { Email } from '@/lib/emails';
import { countFiles, fileSize } from '@/lib/files';
import { languageOf } from '@/lib/highlight';
import { changesTo, wantsWith } from '@/lib/managing';
import { withoutMarks } from '@/lib/markdown';
import { reveal } from '@/lib/reveal';
import { describeSchedules } from '@/lib/schedules';
import { changedLines, skillNote, whoElse } from '@/lib/skills';
import type { Entry, ListChange, Question, SentFile, Service, ToolUse } from '@/lib/types';

const LINES_ON_SCREEN = 12;

export interface ToolView {
    /** What it's doing, in a few words. */
    title: string;
    /** The exact name of a connected tool, because others can have the same title. */
    call?: string;
    /** The app from our list that it goes to. */
    app?: string | null;
    /** Whether the title is a shell command. */
    command?: boolean;
    /** What it wants to write, so its owner can check before saying yes. */
    input?: string;
    /** What that is written in, if it's code. */
    inputLanguage?: string;
    /** An email that it sends or saves. Everything else that it sends is in the `input` then. */
    email?: Email;
    /** What came back. */
    output?: string;
    /** What that is written in, if it's code. */
    outputLanguage?: string;
    /** How the command ended, or `null` if it was cut short. */
    exitCode?: number | null;
    /** Whether the command goes on in the background. */
    goesOn?: boolean;
    /** The ID of the screenshot it took. */
    screenshot?: number;
    /** The ID of the video it recorded. */
    video?: number;
    /** The picture of a page that it goes by, and where on it. */
    picture?: Seen;
    /** The picture it made. */
    made?: MadePicture;
    /** The pages on the web that this came from. */
    sources?: Source[];
}

/** A page on the web, in the words of whoever wrote it. */
export interface Source {
    title: string;
    address: string;
    /** The site it's on, which is what a title can lie about. */
    site: string;
    text: string;
}

/** A picture that a nano had a model make, by its path in `/workspace`. */
export interface MadePicture {
    path: string;
    width?: number;
    height?: number;
}

/** A picture of a page as a nano saw it. */
export interface Seen {
    id: number;
    /** Where it clicked, or where it dragged something from and to, in the picture's pixels. */
    points: Array<[number, number]>;
}

/** What's known about a call that waits for an answer. */
type Asked = Partial<
    Pick<
        Question,
        'arguments' | 'artifact' | 'entry' | 'skill' | 'list' | 'nano' | 'request' | 'mail'
    >
>;

/** What a tool did for someone else, where its name alone wouldn't say much. */
const FOR_OTHERS: Record<string, string> = {
    ask_nano: 'Message another nano',
    tell_nano: 'Message another nano',
    give_files: 'Give files',
    request_takeover: 'Ask for help in its browser',
    request_login: 'Ask for a login',
    pay: 'Pay for something',
    start_subagent: 'Start a subagent',
    message_subagent: 'Write to a subagent',
    stop_subagent: 'Stop a subagent',
    split_off: 'Split off work',
    finish_goal: 'Have its work checked',
    run_on_computer: 'Run a command on another computer',
    check_on_computer: 'Check on a command on another computer',
    stop_on_computer: 'Stop a command on another computer',
};

const EMAILS = { send: 'Send an email', draft: 'Save a draft of an email' };

/** A model writes the numbers, so they can be anything. */
function seen(picture: unknown, ...points: unknown[][]): Seen | undefined {
    const isPoint = (point: unknown[]): point is [number, number] => point.every(Number.isFinite);

    return typeof picture === 'number'
        ? { id: picture, points: points.filter(isPoint) }
        : undefined;
}

const ITS_WINDOWS = 'Its windows open on the desktop.';

const ON_THE_DESKTOP: Record<string, string> = {
    click: 'click',
    double_click: 'double-click',
    right_click: 'right-click',
    drag: 'drag something',
    scroll: 'scroll',
    type: 'type',
    press: 'press keys',
    open: 'open a file',
};

/** The points of a picture that an action on the desktop goes to. */
function pointsOnDesktop({ action, x, y, to_x, to_y }: Record<string, unknown>): unknown[][] {
    switch (action) {
        case 'click':
        case 'double_click':
        case 'right_click':
        case 'scroll':
            return [[x, y]];
        case 'drag':
            return [
                [x, y],
                [to_x, to_y],
            ];
        default:
            return [];
    }
}

/** What an action on the desktop types, presses or opens, and then what the nano says it's for. */
function doneOnDesktop({ action, text, keys, turns, what }: Record<string, unknown>): string {
    const [name, value] =
        action === 'type'
            ? ['Text', text]
            : action === 'open'
              ? ['File', text]
              : action === 'press'
                ? ['Keys', Array.isArray(keys) ? keys.map(asText).join(', ') : '']
                : action === 'scroll'
                  ? ['Turns of the wheel', turns]
                  : [];

    return [name && `${name}: ${reveal(asText(value))}`, reveal(asText(what))]
        .filter(Boolean)
        .join('\n\n');
}

/** Where the files are that came with an answer, or why they aren't there. */
function sentFiles(files: unknown): string {
    if (!Array.isArray(files)) {
        return '';
    }

    return files
        .map(asRecord)
        .map(({ name, path, problem }) =>
            path ? `Saved ${asText(path)}` : `Couldn’t save ${asText(name)}: ${asText(problem)}`,
        )
        .join('\n');
}

/** Describe a tool call for the chat. A model writes the arguments, so they can be anything. */
export function describeTool(
    use: ToolUse,
    services: Service[] = [],
    { arguments: whole, artifact, entry, skill, list, nano, request, mail }: Asked = {},
): ToolView {
    if (use.offered) {
        return { title: `Asked ${use.offered.person} to connect ${use.offered.name}` };
    }

    if (use.private) {
        return { title: FOR_OTHERS[use.tool] ?? toolLabel(use.tool) };
    }

    // Its owner decides from this, so nothing in it may stay hidden...
    const text = (name: string) => reveal(asText(use.arguments[name]));
    const output = use.output && !use.denied ? use.output.value : undefined;
    const result = asRecord(output);
    // Failures, and tools that only return a sentence, come back as text...
    const plain = asText(output).trimEnd();

    const service = serviceCall(use.tool, services);

    if (service) {
        const returned = asText(result.result).trimEnd();
        const email = emailOf(use.tool, use.arguments);
        const inputs = readable(email?.rest ?? use.arguments);

        return {
            title: email
                ? `${EMAILS[email.does]} with ${service.name}`
                : `${service.name}: ${service.tool}`,
            call: service.call,
            app: service.app,
            email,
            input: [request ?? requestOf(use), inputs].filter(Boolean).join('\n'),
            output: reveal(
                [returned || plain, sentFiles(result.files)].filter(Boolean).join('\n\n'),
            ),
        };
    }

    switch (use.tool) {
        case 'run_command':
            return {
                title: text('command') || use.tool,
                command: true,
                input: use.arguments.on_desktop === true ? ITS_WINDOWS : undefined,
                ...ofCommand(result, plain),
            };
        case 'check_command':
            return {
                title: text('wake_me')
                    ? `Go on once it’s over: ${text('wake_me')}`
                    : 'Check on a running command',
                ...ofCommand(result, plain),
            };
        case 'run_on_computer':
            return {
                title: text('command') || use.tool,
                command: true,
                input: `On ${text('computer')}, in ${text('folder') || 'your home folder'}`,
                ...ofOwnCommand(result, plain),
            };
        case 'check_on_computer':
            return {
                title: `Check on a command on ${text('computer')}`,
                ...ofOwnCommand(result, plain),
            };
        case 'stop_on_computer':
            return {
                title: `Stop a command on ${text('computer')}`,
                ...ofOwnCommand(result, plain),
                exitCode: undefined,
            };
        case 'read_result':
            return {
                title: 'Read an older result again',
                output: plain || reveal(asText(result.text)),
            };
        case 'search_chat':
            return {
                title: `Search this chat for “${text('words')}”`,
                output: plain || said(result.messages),
            };
        case 'read_chat':
            return { title: 'Read older messages', output: plain || said(result.messages) };
        case 'find_tools':
            return {
                title: `Look up tools for “${text('query')}”`,
                output:
                    plain ||
                    [ownNames(result.yours), namesIn(result.tools)].filter(Boolean).join('\n'),
            };
        case 'start_coding':
            return {
                title: `Coding in ${reveal(text('workplace'))}: ${reveal(text('name'))}`,
                input: text('task'),
                output: plain,
            };
        case 'continue_coding':
            return {
                title: `Tell the coding agent more, in ${reveal(text('workplace'))}`,
                input: text('message'),
                output: plain,
            };
        case 'stop_coding':
            return { title: 'Stop a coding agent', output: plain };
        case 'list_code_workplaces':
            return {
                title: 'Look at your code workplaces',
                output: plain || namesIn(result.workplaces),
            };
        case 'find_repositories':
            return {
                title: `Look up your repositories on GitHub${text('search') && `: ${text('search')}`}`,
                output: plain || namesIn(result.repositories),
            };
        case 'add_code_workplace':
            return {
                title: `Add a code workplace: ${text('name')}`,
                input: readable(newWorkplace(use.arguments)),
                output: plain,
            };
        case 'change_code_workplace':
            return {
                title: `Change the code workplace “${text('workplace')}”`,
                input: readable(workplaceChanges(use.arguments)),
                output: plain,
            };
        case 'delete_code_workplace':
            return { title: `Delete the code workplace “${text('workplace')}”`, output: plain };
        case 'stop_command':
            return {
                title: 'Stop a running command',
                ...ofCommand(result, plain),
                // It ended because of this, so that's no failure...
                exitCode: undefined,
            };
        case 'remember':
            return {
                title: `Save to ${memoryName(use.arguments.shared === true)}`,
                input: text('fact'),
                output: plain,
            };
        case 'correct_memory':
            return {
                title: entry ? `Correct ${memoryName(entry.shared)}` : 'Correct an entry in memory',
                input: [
                    ...marked('- ', reveal(entry?.text ?? '')),
                    ...marked('+ ', text('fact')),
                ].join('\n'),
                output: plain,
            };
        case 'forget_memory':
            return {
                title: entry
                    ? `Delete from ${memoryName(entry.shared)}`
                    : 'Delete an entry in memory',
                input: marked('- ', reveal(entry?.text ?? '')).join('\n'),
                output: plain,
            };
        case 'list_files':
            return {
                title: `Look in ${workspacePath(text('folder'))}`,
                output: listing(result.entries) || plain,
            };
        case 'read_file':
            return {
                title: `Read ${workspacePath(text('path'))}`,
                output: plain,
                outputLanguage: use.failed ? undefined : languageOf(text('path')),
            };
        case 'search_files':
            return {
                title: `Look for “${text('pattern')}” in ${workspacePath(text('folder'))}`,
                output: plain,
            };
        case 'write_file':
            return {
                title: `Write ${workspacePath(text('path'))}`,
                input: text('content'),
                inputLanguage: languageOf(text('path')),
                output: use.failed ? plain : '',
            };
        case 'edit_file':
            return {
                title: `Edit ${workspacePath(text('path'))}`,
                input: edits(use.arguments)
                    .flatMap((edit) => [
                        ...marked('- ', reveal(asText(edit.old))),
                        ...marked('+ ', reveal(asText(edit.new))),
                    ])
                    .join('\n'),
                inputLanguage: 'diff',
                output: use.failed ? plain : '',
            };
        case 'web_search':
            return {
                title: `Search the web for “${text('query')}”`,
                output: Array.isArray(result.results)
                    ? [
                          result.results.length === 0 ? 'Nothing found.' : '',
                          result.service ? `Searched with ${by(result)}.` : '',
                      ]
                          .filter(Boolean)
                          .join(' ')
                    : plain,
                sources: sources(result.results),
            };
        case 'fetch_page': {
            const { next, passages, ...read } = asRecord(result.page);
            const found = Array.isArray(passages)
                ? passages.map((one) => asText(asRecord(one).text)).join('\n…\n')
                : asText(read.text);

            return {
                title: text('find')
                    ? `Look for “${text('find')}” on ${text('address')}`
                    : `Read ${text('address')}`,
                output:
                    [
                        read.service ? `Read by ${by(read)}.` : '',
                        read.pages ? `Pages ${asText(read.pages)}.` : '',
                        reveal(found),
                        typeof next === 'number' || read.more === true ? '…' : '',
                        asText(read.note),
                    ]
                        .filter(Boolean)
                        .join('\n') || plain,
                sources: sources([{ ...read, text: '' }]),
            };
        }
        case 'open_page':
            return { title: `Open ${text('address')}`, output: page(result) || plain };
        case 'read_page':
            return { title: 'Read the open page', output: page(result) || plain };
        case 'click':
            return {
                title: `On ${site(text('site'))}: click “${text('label')}”`,
                output: page(result) || plain,
            };
        case 'type_text':
            return {
                title: `On ${site(text('site'))}: type in “${text('label')}”${use.arguments.submit === true ? ' and press Enter' : ''}`,
                input: text('text'),
                output: page(result) || plain,
            };
        case 'choose':
            return {
                title: `On ${site(text('site'))}: choose in “${text('label')}”`,
                input: texts(use.arguments.options).join('\n'),
                output: page(result) || plain,
            };
        case 'fill_form':
            return {
                title: `On ${site(text('site'))}: fill in a form${formButton(use.arguments.button)}`,
                input: filledIn(use.arguments.fields),
                output: page(result) || plain,
            };
        case 'upload_file':
            return {
                title: `On ${site(text('site'))}: upload to “${text('label')}”`,
                input: texts(use.arguments.files).map(workspacePath).join('\n'),
                output: page(result) || plain,
            };
        case 'list_logins':
            return { title: 'Look at your saved logins', output: plain };
        case 'sign_in':
            return {
                title: `On ${site(text('site'))}: sign in with your saved login${formButton(use.arguments.button)}`,
                input: signsIn(use.arguments.fields),
                output: page(result) || plain,
            };
        case 'request_login':
            return { title: `Ask you for a login for ${site(text('site'))}`, output: plain };
        case 'list_payment_cards':
            return { title: 'Look at your payment cards', output: plain };
        case 'pay':
            return {
                title: `On ${site(text('site'))}: pay ${text('amount')}`,
                input: text('purchase'),
                output: page(result) || plain,
            };
        case 'use_tab':
            return {
                title: use.arguments.close === true ? 'Close a tab' : 'Go to another tab',
                output: page(result) || plain,
            };
        case 'see_page':
        case 'scroll_page':
            return {
                title: use.tool === 'see_page' ? 'Look at the page' : 'Scroll the page',
                output: downloaded(result) || plain,
                picture: seen(result.picture),
            };
        case 'click_at':
            return {
                title: `On ${site(text('site'))}: click at a point`,
                input: text('what'),
                output: downloaded(result) || plain,
                picture: seen(use.arguments.picture, [use.arguments.x, use.arguments.y]),
            };
        case 'drag_at':
            return {
                title: `On ${site(text('site'))}: drag something`,
                input: text('what'),
                output: downloaded(result) || plain,
                picture: seen(
                    use.arguments.picture,
                    [use.arguments.x, use.arguments.y],
                    [use.arguments.to_x, use.arguments.to_y],
                ),
            };
        case 'press_keys': {
            const keys = Array.isArray(use.arguments.keys) ? use.arguments.keys.map(asText) : [];

            return {
                title: `On ${site(text('site'))}: ${text('text') ? 'type' : 'press keys'}`,
                input: [
                    text('text'),
                    keys.length > 0 ? `Then press ${reveal(keys.join(', '))}` : '',
                ]
                    .filter(Boolean)
                    .join('\n'),
                output: downloaded(result) || plain,
                picture: seen(result.picture),
            };
        }
        case 'see_desktop':
            return { title: 'Look at its desktop', output: plain, picture: seen(result.picture) };
        case 'use_desktop':
            return {
                title: `On its desktop: ${ON_THE_DESKTOP[text('action')] ?? 'do something'}`,
                input: doneOnDesktop(use.arguments),
                output: plain,
                picture: seen(use.arguments.picture, ...pointsOnDesktop(use.arguments)),
            };
        case 'take_screenshot':
            return {
                title: 'Take a screenshot',
                output: plain,
                screenshot: typeof result.screenshot === 'number' ? result.screenshot : undefined,
            };
        case 'record_screen':
            return recorded(text('action'), result, plain);
        case 'show_video':
            return typeof result.video === 'number'
                ? { title: 'Video', video: result.video }
                : { title: `Show ${text('path')}`, output: plain };
        case 'ask_nano':
            return {
                title: 'Message another nano',
                input: [text('request'), filePaths(use.arguments.files)]
                    .filter(Boolean)
                    .join('\n\n'),
                output: plain,
            };
        case 'tell_nano':
            return {
                title: 'Message another nano',
                input: [text('message'), filePaths(use.arguments.files)]
                    .filter(Boolean)
                    .join('\n\n'),
                output: plain,
            };
        case 'list_nanos':
            return { title: 'Look at the other nanos', output: plain };
        case 'list_models':
            return { title: 'See which models you have', input: text('search'), output: plain };
        case 'create_nano':
        case 'change_nano':
        case 'set_nano_aside':
        case 'bring_back_nano':
        case 'stop_nano':
            return {
                title: wantsWith(use.tool, nano),
                input: nano ? changesTo(nano) : readable(use.arguments),
                output: plain,
            };
        case 'make_group':
            return {
                title: `Make a group: ${text('name')}`,
                input: `With ${namesOf(use.arguments.nanos)}`,
                output: result.group === undefined ? plain : '',
            };
        case 'change_group':
            return {
                title: `Change the group “${text('current_name')}”`,
                input: groupChanges(use.arguments).join('\n'),
                output: result.group === undefined ? plain : '',
            };
        case 'post_to_group':
            return {
                title: `Write to the group “${text('group')}”`,
                input: text('text'),
                output: result.group === undefined ? plain : '',
            };
        case 'give_files': {
            const given = Array.isArray(result.given) ? result.given.map(asText) : [];
            const to = asText(result.to);

            return {
                title: given.length > 0 ? `Gave ${gifts(given, to)}` : 'Give files',
                input: [
                    text('message'),
                    filePaths(use.arguments.files),
                    use.arguments.as_pdf === true ? 'As a PDF' : '',
                ]
                    .filter(Boolean)
                    .join('\n\n'),
                output: given.length > 0 ? '' : asText(result.note) || plain,
            };
        }
        case 'start_subagent':
            return {
                title: `Gave ${text('name') || 'a subagent'} a task`,
                input: text('task'),
                output: result.id === undefined ? plain : '',
            };
        case 'message_subagent':
            return {
                title: `Wrote to ${asText(result.name) || 'a subagent'}`,
                input: text('text'),
                output: result.id === undefined ? plain : '',
            };
        case 'look_at_subagents':
            return { title: 'Check on its subagents', output: plain };
        case 'stop_subagent':
            return { title: `Stop ${asText(result.name) || 'a subagent'}`, output: plain };
        case 'finish_goal':
            return {
                title: 'Have its work checked',
                input: text('proof'),
                output:
                    result.done === true
                        ? 'It’s done.'
                        : asText(result.missing) || asText(result.unclear) || plain,
            };
        case 'wait_for':
            return {
                title: 'Wait before it goes on',
                input: text('reason'),
                output: asText(result.until) ? `Until ${asText(result.until)}` : plain,
            };
        case 'join_meeting':
            return {
                title: `Join a ${asText(result.platform)} meeting`.replace('  ', ' '),
                input: [text('link'), text('purpose')].filter(Boolean).join('\n\n'),
                output: result.meeting === undefined ? plain : 'On its way.',
            };
        case 'read_transcript':
            return {
                title: use.arguments.id
                    ? `Read ${reveal(asText(result.name)) || 'what was said'}`
                    : 'Look for what was said',
                output: use.arguments.id ? asText(result.text) || plain : plain,
            };
        case 'read_mail':
            if (use.arguments.sent === true) {
                return {
                    title: use.arguments.id
                        ? `Read its mail “${reveal(asText(result.subject))}”`
                        : 'Look at the mail it sent',
                    input: text('search'),
                    output: use.arguments.id ? asText(result.text) || plain : plain,
                };
            }

            return {
                title: use.arguments.id
                    ? `Read the mail from ${reveal(asText(result.from)) || 'someone'}`
                    : 'Look at mail from others',
                input: text('search'),
                output: use.arguments.id ? asText(result.text) || plain : plain,
            };
        case 'answer_mail': {
            const email = ownMail(use, mail);

            return {
                title: `Answer ${text('to') || 'a mail'}`,
                // One without files or copies is only its text...
                ...(email.lines.length > 1 ? { email } : { input: text('text') }),
                output: onItsWay(result) ?? plain,
            };
        }
        case 'write_mail': {
            const email = ownMail(use, mail);

            return {
                title: `Write to ${reveal(email.lines[0]?.[1] ?? '') || 'someone'}`,
                email,
                output: onItsWay(result) ?? plain,
            };
        }
        case 'place_call':
            return {
                title: `Call ${text('who') || 'someone'}`,
                input: [
                    [text('number'), text('language')].filter(Boolean).join(', '),
                    text('goal'),
                    maySay(use.arguments.may_say),
                ]
                    .filter(Boolean)
                    .join('\n\n'),
                output: result.call === undefined ? plain : 'It’s ringing.',
            };
        case 'leave_meeting':
            return {
                title: 'Leave a meeting',
                output: result.meeting === undefined ? plain : 'Leaving.',
            };
        case 'ask_question':
            return {
                title: 'Ask you something',
                input: text('question'),
                output: use.failed ? plain : '',
            };
        case 'ask_owner':
            return { title: 'Say that it needs you', input: text('question'), output: '' };
        case 'split_off':
            return { title: 'Split off work', output: plain };
        case 'request_takeover':
            return { title: 'Ask you to use its browser', input: text('reason'), output: plain };
        case 'create_routine':
            return {
                title: [
                    `Set up a routine${forNano(use.arguments, 'for')}: ${text('name')}`,
                    reveal(describeSchedules(use.arguments.when)),
                    ...eventChanges(use.arguments),
                    ...checkChanges(use.arguments),
                ].join('\n'),
                input: text('instruction'),
                output: nextRun(result) || plain,
            };
        case 'change_routine':
            return {
                title: [
                    `Change the routine “${text('current_name')}”${forNano(use.arguments, 'of')}`,
                    ...routineChanges(use.arguments),
                ].join('\n'),
                input: text('instruction'),
                output: nextRun(result) || plain,
            };
        case 'delete_routine':
            return {
                title: `Delete the routine “${text('name')}”${forNano(use.arguments, 'of')}`,
                output: plain,
            };
        case 'list_routines':
            return {
                title: `Look at ${nameOf(use.arguments.for_nano) ? `the routines${forNano(use.arguments, 'of')}` : 'its routines'}`,
                output: routineNames(result.routines) || plain,
            };
        case 'make_page':
        case 'change_page': {
            const { title: _, ...rest } = use.arguments;
            const which = artifact ? `the page “${reveal(artifact)}”` : 'a page';
            const doing = use.tool === 'make_page' ? 'Make a page' : `Change ${which}`;

            return {
                title: text('title') ? `${doing}: ${text('title')}` : doing,
                input: readable(rest),
                output: plain,
            };
        }
        // Once they're answered the server only sends how long their texts are, because the artifact has them...
        case 'make_artifact':
            return {
                title: `Make ${madeOf(text('kind'))}${text('title') && `: ${text('title')}`}`,
                input: whole && sourceChange(whole),
                output: plain,
            };
        case 'change_artifact':
            return {
                title: `Change ${artifact ? `“${reveal(artifact)}”` : 'an artifact'}${text('title') && `: ${text('title')}`}`,
                input: whole && sourceChange(whole),
                output: plain,
            };
        case 'list_pages':
            return { title: 'Look at which artifacts there are', output: plain };
        case 'look_at_page':
            return {
                title: result.title ? `Read “${reveal(asText(result.title))}”` : 'Read an artifact',
                output: result.source === undefined ? plain : undefined,
            };
        case 'answer_comment':
            return {
                title: `Answer a comment on ${artifact ? `“${reveal(artifact)}”` : 'an artifact'}`,
                input: text('text'),
                output: plain,
            };
        case 'read_artifact_data': {
            const { id: _, ...rest } = use.arguments;

            return {
                title: 'Read what an artifact remembers',
                input: readable(rest),
                output: plain,
            };
        }
        case 'save_artifact_data':
            return {
                title: `Change what ${artifact ? `“${reveal(artifact)}”` : 'an artifact'} remembers`,
                input: entries(use.arguments.changes),
                output: plain,
            };
        case 'make_list': {
            const { name: _, ...rest } = use.arguments;

            return {
                title: text('name') ? `Make a list: ${text('name')}` : 'Make a list',
                input: readable(rest),
                output: plain,
            };
        }
        case 'change_list':
            return changeToList('Change a list', use, list, plain);
        case 'list_lists':
            return { title: 'Look at which lists there are', output: plain };
        case 'read_records':
            return {
                title: result.list
                    ? `Read the list “${reveal(asText(result.list))}”`
                    : 'Read a list',
                input: readable(use.arguments),
                output: plain,
            };
        case 'save_records':
            return changeToList('Save to a list', use, list, plain);
        case 'delete_records':
            return changeToList('Delete from a list', use, list, plain);
        case 'list_tasks':
            return {
                title: 'Look at the board of tasks',
                input: readable(use.arguments),
                output: plain,
            };
        case 'look_at_task':
            return { title: taskTitle(use, asText(result.title)), output: plain };
        case 'add_task': {
            const { title: _, ...rest } = use.arguments;

            return {
                title: `Add a task: ${text('title')}`,
                input: readable(rest),
                output: plain,
            };
        }
        case 'change_task':
        case 'comment_on_task': {
            const { task: _, current_title: called, version: __, ...rest } = use.arguments;

            return {
                title: taskTitle(use, asText(called)),
                input: readable(rest),
                output: plain,
            };
        }
        case 'save_picture':
            return {
                title: `Save the picture at ${text('address')}`,
                output: result.path ? workspacePath(reveal(asText(result.path))) : plain,
            };
        case 'save_linked_file':
            return {
                title: `Save the file at ${text('address')}`,
                output: reveal(sentFiles(result.files)) || plain,
            };
        case 'make_picture': {
            const { prompt: _, picture, shape, ...rest } = use.arguments;
            const from = asText(picture);

            return {
                title: from
                    ? `Change the picture ${workspacePath(reveal(from))}`
                    : `Make a ${SHAPES[asText(shape)] ?? ''}picture`,
                input: [
                    text('prompt'),
                    from && shape ? `Shape: ${text('shape')}` : '',
                    readable(rest),
                ]
                    .filter(Boolean)
                    .join('\n\n'),
                output: madePicture(use)
                    ? asText(result.cost) && `Cost ${reveal(asText(result.cost))}`
                    : plain,
                made: madePicture(use),
            };
        }
        case 'offer_app':
            return {
                title: `Offer to connect ${text('app')}`,
                output: asText(result.note) || plain,
            };
        case 'show_pull_request':
            return {
                title: `Show the pull request at ${text('link')}`,
                output: asText(result.note) || plain,
            };
        case 'report_work':
            return {
                title: `Report to your work history: ${text('title')}`,
                input: [text('subject'), text('text')].filter(Boolean).join('\n\n'),
                output: asText(result.left_out) || (use.failed ? plain : ''),
            };
        case 'use_skill':
            return { title: `Load the skill “${text('name')}”`, output: use.failed ? plain : '' };
        case 'save_skill':
            return {
                title: `Save a skill for ${use.arguments.shared === true ? 'all your nanos' : 'itself'}: ${text('name')}`,
                input: skillText(text('description'), text('steps')),
                output: use.failed ? plain : '',
            };
        case 'change_skill':
            return {
                title: `Change the skill “${text('name')}”${skill ? whoElse(skill) : ''}`,
                input: skill
                    ? changedLines(
                          skillText(skill.description, skill.steps),
                          skillText(
                              asText(use.arguments.description ?? skill.description),
                              asText(use.arguments.steps ?? skill.steps),
                          ),
                      )
                    : skillText(text('description'), text('steps')),
                output: use.failed ? plain : '',
            };
        default:
            return {
                title: reveal(use.tool),
                output: plain || (output ? JSON.stringify(output, null, 2) : ''),
            };
    }
}

/** Messages a nano looked up, each with who wrote it. */
function said(messages: unknown): string {
    return asList(messages)
        .map(
            (message) =>
                `${asText(message.at)}, ${reveal(asText(message.from))}:\n${reveal(asText(message.text))}`,
        )
        .join('\n\n');
}

function asList(value: unknown): Record<string, unknown>[] {
    return Array.isArray(value) ? value.map(asRecord) : [];
}

const TASK_COLUMNS: Record<string, string> = {
    todo: 'To do',
    doing: 'Doing',
    review: 'Review',
    done: 'Done',
    wont_do: 'Won’t do',
};

/** What a call does to a task, by the name it has on the board. */
function taskTitle({ tool, arguments: said }: ToolUse, name: string): string {
    const number = typeof said.task === 'number' ? `task ${said.task}` : 'a task';
    const task = name ? `${number} “${reveal(name)}”` : number;
    const column = TASK_COLUMNS[asText(said.status)];

    switch (tool) {
        case 'look_at_task':
            return `Read ${task}`;
        case 'comment_on_task':
            return `Comment on ${task}`;
        default:
            return column ? `Move ${task} to ${column}` : `Change ${task}`;
    }
}

/** Its owner gets it in words while it waits, because the call only has ids. */
function changeToList(
    title: string,
    use: ToolUse,
    list: ListChange | null | undefined,
    output: string,
): ToolView {
    return {
        title: list ? reveal(list.title) : title,
        input: list?.what ? reveal(list.what) : readable(use.arguments),
        output,
    };
}

/** A server's name for a tool, as words. Unusual names stay as they are, so they can't mislead. */
export function toolLabel(name: string): string {
    if (!/^[a-z0-9]+([_-][a-z0-9]+)*$/i.test(name)) {
        return reveal(name);
    }

    const words = name.replace(/[_-]/g, ' ').replace(/([a-z0-9])(?=[A-Z])/g, '$1 ');
    // Initials such as PR stay in capitals...
    const plain = words.replace(/\b[A-Z][a-z]+\b/g, (word) => word.toLowerCase());

    return plain.charAt(0).toUpperCase() + plain.slice(1);
}

/** The servers that turned a nano away since its owner last wrote, and still want a new sign-in. */
export function signInsNeeded(entries: Entry[], services: Service[]): Service[] {
    const last = entries.findLastIndex((entry) => entry.kind === 'said' && entry.by === 'user');
    const failed = new Set(
        entries
            .slice(last + 1)
            .map((entry) =>
                entry.kind === 'used' && entry.failed
                    ? serviceCall(entry.tool, services)?.id
                    : undefined,
            ),
    );

    return services.filter(({ id, needs_sign_in }) => needs_sign_in && failed.has(id));
}

/** Which connected server a call goes to. Our own tools never have two underscores in a row. */
export function serviceCall(name: string, services: Service[]) {
    const at = name.indexOf('__');

    if (at < 1) {
        return undefined;
    }

    const slug = name.slice(0, at);
    const service = services.find((known) => known.slug === slug);

    return {
        // One that was removed since is only known by the name in the call...
        name: reveal(service?.name ?? slug),
        id: service?.id,
        app: service?.app,
        call: reveal(name),
        tool: toolLabel(name.slice(at + 2)),
        review: service?.to_review[name],
    };
}

/**
 * What a call asked of an API, as it was kept with the answer. One that failed has it in its output, and
 * the words for one that was denied are in `src/actions/approvals.rs`.
 */
function requestOf({ output, denied }: ToolUse): string | null {
    const value = output?.value;
    const [, request = ''] = denied
        ? (/^Your owner said no to this\. It was: (.+)$/.exec(asText(value)) ?? [])
        : ['', asText(asRecord(value).request)];

    return request && reveal(request);
}

interface NamedCall {
    tool: string;
    call: string;
}

/** Tools by the words in their names, or by their exact names where one of the `others` reads the same. */
export function toolNames(uses: NamedCall[], others: NamedCall[]): string {
    const isAlone = ({ tool, call }: NamedCall) =>
        others.every((other) => other.tool !== tool || other.call === call);

    return [...new Set(uses.map((use) => `“${isAlone(use) ? use.tool : use.call}”`))].join(', ');
}

function namesIn(listed: unknown): string {
    return asList(listed)
        .map(({ name }) => reveal(asText(name)))
        .join('\n');
}

function ownNames(listed: unknown): string {
    return Array.isArray(listed) ? listed.map((name) => reveal(asText(name))).join('\n') : '';
}

/** Inputs as lines of `name: value`, with everything in them on screen. */
/** Each entry that an artifact would remember or forget, on a line of its own. */
function entries(changes: unknown): string {
    return asList(changes)
        .map(({ key, value }) =>
            typeof value === 'string'
                ? `${reveal(asText(key))}: ${reveal(value)}`
                : `Delete ${reveal(asText(key))}`,
        )
        .join('\n');
}

function readable(input: Record<string, unknown>): string {
    return Object.entries(input)
        .map(([name, value]) => {
            const text = reveal(
                typeof value === 'string' ? value : (JSON.stringify(value, null, 2) ?? ''),
            );

            // Indented, so a value can't pass for another input...
            return text.includes('\n')
                ? `${reveal(name)}:\n${text.replace(/^/gm, '    ')}`
                : `${reveal(name)}: ${text}`;
        })
        .join('\n');
}

/** The files a nano gave whoever it works for, which the chat shows in place of the call. */
export function givenFiles({ tool, output }: ToolUse, nanoId: number): SentFile[] | undefined {
    const { files } = asRecord(output?.value);

    if (tool !== 'give_files' || !Array.isArray(files) || files.length === 0) {
        return undefined;
    }

    return files.map(asRecord).map((file) => ({
        id: Number(file.id),
        name: reveal(asText(file.name)),
        size: Number(file.size),
        image: file.image === true,
        href: `/nanos/${nanoId}/given/${Number(file.id)}`,
    }));
}

/** Files that a nano gave, and who got them, unless that's the group. */
function gifts(names: string[], to: string): string {
    const files = names.length === 1 ? reveal(names.join('')) : countFiles(names.length);

    return to ? `${reveal(to)} ${files}` : files;
}

/** What the browser downloaded on the way. */
function downloaded(result: Record<string, unknown>): string {
    const { saved, lost } = asRecord(result.downloads);

    return [
        ...texts(saved).map((path) => `Downloaded ${workspacePath(path)}`),
        ...texts(lost).map((why) => `Not downloaded: ${why}`),
    ].join('\n');
}

/** What goes into each field. A value with more lines is set in, so none can pass for another field. */
function filledIn(fields: unknown): string {
    const all = Array.isArray(fields) ? fields.map(asRecord) : [];

    return all
        .map(({ label, value }) => {
            const said = reveal(asText(value)).replaceAll('\n', '\n    ');

            return `“${oneLine(asText(label))}”: ${said}`;
        })
        .join('\n');
}

/** Which part of a login goes in which field. */
function signsIn(fields: unknown): string {
    const all = Array.isArray(fields) ? fields.map(asRecord) : [];

    return all
        .map(({ label, what }) => `“${oneLine(asText(label))}”: the ${oneLine(asText(what))}`)
        .join('\n');
}

function formButton(button: unknown): string {
    const label = asText(asRecord(button).label);

    return label ? ` and press “${oneLine(label)}”` : '';
}

function oneLine(text: string): string {
    return reveal(text.replaceAll(/\s+/g, ' '));
}

function texts(value: unknown): string[] {
    return Array.isArray(value) ? value.map((one) => reveal(asText(one))) : [];
}

/** The paths a nano gave of files on its computer. */
/** A mail from a nano's own address. While it waits, that's how it was worked out for the card. */
function ownMail({ arguments: given }: ToolUse, shown: Question['mail']): Email {
    const { to, cc, subject, files } = shown ?? {
        to: textsOf(given.to),
        cc: textsOf(given.cc),
        subject: asText(given.subject),
        files: textsOf(given.files).map((path) => ({ path, size: undefined })),
    };
    const lines: [string, string][] = [
        ['To', to.join(', ')],
        ['Cc', cc.join(', ')],
        ['Subject', subject],
        [
            'Files',
            files
                .map(({ path, size }) =>
                    size === undefined ? path : `${path} (${fileSize(size)})`,
                )
                .join('\n'),
        ],
    ];

    return {
        does: 'send',
        lines: lines.filter(([, value]) => value),
        text: asText(given.text),
        rest: {},
    };
}

function textsOf(given: unknown): string[] {
    return (Array.isArray(given) ? given : [given]).map(asText).filter(Boolean);
}

function onItsWay(result: Record<string, unknown>): string | undefined {
    if (result.note === undefined) {
        return undefined;
    }

    return result.sent === undefined ? 'It’s on its way.' : 'It’s on its way, as you changed it.';
}

function filePaths(files: unknown): string {
    const paths = texts(files);

    return paths.length > 0 ? `Files:\n${paths.join('\n')}` : '';
}

function memoryName(shared: boolean): string {
    return shared ? 'the memory all your nanos share' : 'its own memory';
}

function skillText(description: string, steps: string): string {
    return [description && `When to use it: ${description}`, steps].filter(Boolean).join('\n\n');
}

/** One line for a tool that needs no more than that. Undefined for any other. */
export function shortNote(use: ToolUse): string | undefined {
    return memoryNote(use) ?? skillNote(use);
}

/** One line for a memory tool that needs no answer. Undefined for any other tool. */
export function memoryNote(use: ToolUse): string | undefined {
    if (use.private) {
        return undefined;
    }

    const text = (name: string) => reveal(asText(use.arguments[name]));
    const outcome = (done: string, failed: string, denied: string) =>
        use.denied ? denied : use.failed ? failed : done;
    const secret = secretIn(use);

    // Without the text, or the chat would show what the memory may not have...
    if (secret && use.tool === 'remember') {
        return `Not saved to memory: that may hold ${secret}.`;
    }

    if (secret && use.tool === 'correct_memory') {
        return `Didn’t correct its memory: that may hold ${secret}.`;
    }

    switch (use.tool) {
        case 'remember':
            return `${outcome('Remembered', 'Couldn’t save to memory', 'Not saved to memory')}: ${text('fact')}`;
        case 'correct_memory':
            return `${outcome('Corrected its memory', 'Couldn’t correct its memory', 'Didn’t correct its memory')}: ${text('fact')}`;
        case 'forget_memory':
            return outcome(
                reveal(asText(use.output?.value)) || 'Forgetting an entry',
                'Couldn’t forget an entry.',
                'Didn’t forget an entry.',
            );
        case 'recall_memory':
            return `${outcome('Searched its memory', 'Couldn’t search its memory', 'Didn’t search its memory')} for “${text('query')}”`;
        default:
            return undefined;
    }
}

/** Where its owner can keep what was kept out of memory, if there's a place for it. */
export function placeForSecret(use: ToolUse): { href: string; label: string } | undefined {
    switch (secretIn(use)) {
        case 'a password':
        case 'a card number':
            return { href: '/settings/keychain', label: 'Open Keychain' };
        case 'a key':
            return { href: '/settings/connections', label: 'Open Apps' };
        default:
            return undefined;
    }
}

/** What kind of secret kept something out of memory. Goes by how the server starts its answer to the nano. */
function secretIn(use: ToolUse): string | undefined {
    return use.failed
        ? /^Nothing was saved, because this seems to have (.+?) in it,/.exec(
              asText(use.output?.value),
          )?.[1]
        : undefined;
}

/**
 * Why a call never ran or finished, in a word or two, or nothing if it did. Goes by how the server starts its
 * answer to the nano.
 */
export function whyNotRun(use: ToolUse): string | undefined {
    if (!use.denied && !use.failed) {
        return undefined;
    }

    const answer = asText(use.output?.value);

    // What was cut off gets an answer once the nano is told to go on...
    if (answer.startsWith('Interrupted before finishing.')) {
        return 'stopped';
    }

    if (/^Your owner (already )?said no to /.test(answer)) {
        return 'denied';
    }

    if (answer.startsWith('Your owner blocked ')) {
        return 'blocked';
    }

    const heldBack = HELD_BACK.some((start) => answer.startsWith(start));

    return use.denied || heldBack ? 'not run' : undefined;
}

const HELD_BACK = [
    'Your owner wants to be asked ',
    'You may not use this tool any more.',
    'This is Nanocrew itself,',
    'This tool works differently now,',
    'Your owner was asked to use your browser,',
    'Your owner lets you use no computer ',
    'Your owner stopped everything on that computer,',
    'That computer changed or is gone ',
];

/** What a command came to, or how far it is. */
function ofCommand(result: Record<string, unknown>, plain: string) {
    const goesOn = typeof result.running === 'string';

    return {
        output: asText(result.output).trimEnd() || plain,
        exitCode: goesOn ? undefined : (result.exit_code as number | null | undefined),
        goesOn,
    };
}

/** One on its owner's computer, which can end in more ways. */
function ofOwnCommand(result: Record<string, unknown>, plain: string) {
    const seen = ofCommand(result, plain);

    return { ...seen, output: [seen.output, asText(result.note)].filter(Boolean).join('\n\n') };
}

/** A recording that starts or ends. The video comes with the end. */
function recorded(
    action: string,
    result: Record<string, unknown>,
    output: string | undefined,
): Partial<ToolView> & Pick<ToolView, 'title'> {
    if (action === 'copy') {
        return { title: 'Copy a video to its files', output: asText(result.file) || output };
    }

    if (action !== 'stop') {
        const screen = action === 'start_desktop' ? 'desktop' : 'browser';

        return { title: `Start recording its ${screen}`, output };
    }

    if (typeof result.video !== 'number') {
        return { title: 'Stop recording', output };
    }

    return {
        title: `Recording of its ${result.screen === 'desktop' ? 'desktop' : 'browser'}`,
        video: result.video,
        output: result.ended_early ? 'It ended before the nano stopped it.' : undefined,
    };
}

const SHAPES: Record<string, string> = { square: 'square ', wide: 'wide ', tall: 'tall ' };

function madePicture({ output }: ToolUse): MadePicture | undefined {
    const { path, width, height } = asRecord(output?.value);

    if (typeof path !== 'string') {
        return undefined;
    }

    return {
        path,
        width: typeof width === 'number' ? width : undefined,
        height: typeof height === 'number' ? height : undefined,
    };
}

/** Whether a call was cut off. Goes by what the server fills in for one without a result. */
export function wasStopped(use: ToolUse): boolean {
    return use.failed && asText(use.output?.value).startsWith('Interrupted before finishing.');
}

const ON_THE_COMPUTER = new Set([
    'run_command',
    'check_command',
    'stop_command',
    'list_files',
    'read_file',
    'search_files',
    'write_file',
    'edit_file',
    'open_page',
    'read_page',
    'click',
    'type_text',
    'fill_form',
    'sign_in',
    'pay',
    'take_screenshot',
    'record_screen',
    'show_video',
    'make_picture',
    'save_linked_file',
    'give_files',
]);

/** What a call without a result is doing. The first one that needs the computer waits for it. */
export function whileRunning(use: ToolUse, startingComputer: boolean): string {
    return startingComputer && ON_THE_COMPUTER.has(use.tool) ? 'starting its computer' : 'running';
}

/** What a call changes in a file. Older ones only had one change. */
function edits(given: Record<string, unknown>): Record<string, unknown>[] {
    return Array.isArray(given.edits) ? given.edits.map(asRecord) : [given];
}

/** A path the way the nano's own shell would write it. */
export function workspacePath(path: string): string {
    const inside = path.replace(/^\/workspace(?=\/|$)/, '').replace(/^(\.?\/)+/, '');

    return inside === '' || inside === '.' ? '/workspace' : `/workspace/${inside}`;
}

/** The part of an address that the server holds the browser to. It goes first, before a page's words. */
function site(address: string): string {
    const known = /^https?:/i.test(address) && URL.canParse(address);

    return known ? new URL(address).origin : address || 'an unknown site';
}

/** How long something is, when there's more of it than fits on screen. */
export function lineCount(text: string): string | null {
    const lines = text.replace(/\n$/, '').split('\n').length;

    return lines > LINES_ON_SCREEN ? `${lines.toLocaleString('en')} lines` : null;
}

const MADE = new Map([
    ['document', 'a document'],
    ['code', 'code'],
    ['drawing', 'a drawing'],
    ['html', 'HTML'],
    ['sheet', 'a spreadsheet'],
]);

/** What a nano makes, in words. */
function madeOf(kind: string): string {
    return MADE.get(kind) ?? 'an artifact';
}

/** All that a call writes into an artifact, for whoever decides about it. */
function sourceChange({ language, source, file, edits }: Record<string, unknown>): string {
    const written = Object.entries({ language, source, file }).filter(([, value]) => asText(value));
    const changes = (Array.isArray(edits) ? edits : [])
        .map(asRecord)
        .map(({ find, replace }) =>
            [...marked('- ', reveal(asText(find))), ...marked('+ ', reveal(asText(replace)))].join(
                '\n',
            ),
        );

    return [readable(Object.fromEntries(written)), ...changes].filter(Boolean).join('\n\n');
}

function page(result: Record<string, unknown>): string {
    const { address, title, text, note, dismissed } = asRecord(result.page);

    return [
        asText(address),
        asText(title),
        dismissed ? `Closed a pop-up: ${asText(dismissed)}` : '',
        downloaded(result),
        asText(note),
        asText(text),
    ]
        .filter(Boolean)
        .join('\n');
}

/** Which service did it, and for how much if that has a price. */
function by({ service, cost }: Record<string, unknown>): string {
    const name = reveal(asText(service));

    return asText(cost) ? `${name}, for ${reveal(asText(cost))}` : name;
}

/** Each page once, and only what's surely one on the web gets a link. */
function sources(found: unknown): Source[] | undefined {
    const pages = new Map<string, Source>();

    for (const one of (Array.isArray(found) ? found : []).map(asRecord)) {
        const address = asText(one.address);

        if (/^https?:\/\//i.test(address) && URL.canParse(address) && !pages.has(address)) {
            pages.set(address, {
                title: reveal(asText(one.title) || address),
                address,
                site: new URL(address).host,
                text: reveal(withoutMarks(asText(one.text))),
            });
        }
    }

    return pages.size > 0 ? [...pages.values()] : undefined;
}

function listing(entries: unknown): string {
    if (!Array.isArray(entries)) {
        return '';
    }

    return entries.length === 0
        ? 'Nothing here.'
        : entries
              .map(asRecord)
              .map(({ name, kind }) => `${asText(name)}${kind === 'folder' ? '/' : ''}`)
              .join('\n');
}

function routineChanges(change: Record<string, unknown>): string[] {
    const { name, when, active } = change;
    const changes = [];

    if (typeof name === 'string') {
        changes.push(`New name: ${reveal(name)}`);
    }

    if (when !== undefined && when !== null) {
        changes.push(reveal(describeSchedules(when)));
    }

    changes.push(...eventChanges(change), ...checkChanges(change));

    if (typeof active === 'boolean') {
        changes.push(active ? 'Start it again' : 'Pause it');
    }

    return changes;
}

/** What a nano says about the events that start a routine. */
function eventChanges({ only_when: words, webhook, github }: Record<string, unknown>): string[] {
    const changes = [];

    if (webhook !== undefined && webhook !== null) {
        changes.push(
            webhook === false
                ? 'Remove its webhook, so its address and key stop working'
                : 'A webhook starts it, with a key that you make',
        );
    }

    if (Array.isArray(github) && github.length === 0) {
        changes.push('Remove GitHub, so its address and secret stop working');
    } else if (github !== undefined && github !== null) {
        changes.push(
            `On GitHub, these start it, with a secret that you make: ${listed(github, ', ')}`,
        );
    }

    if (Array.isArray(words) && words.length === 0) {
        changes.push('Every event starts it, whatever it says');
    } else if (words !== undefined && words !== null) {
        changes.push(`Events only start it with ${listed(words, ' or ')}`);
    }

    return changes;
}

/** What a nano says about looking first, and about how long a routine waits. */
function checkChanges({ check, wait_until: until }: Record<string, unknown>): string[] {
    const changes = [];

    if (typeof until === 'string') {
        changes.push(
            until.trim() === ''
                ? 'Go on for good, instead of waiting for one thing'
                : `Wait for it until ${reveal(until.replace('T', ' '))}`,
        );
    }

    if (typeof check === 'string') {
        changes.push(
            check.trim() === ''
                ? 'Take its check away'
                : `Each time, this command looks first whether there’s anything to do: ${reveal(check)}`,
        );
    }

    return changes;
}

/** What should be a list of words, with nothing hidden when a model got it wrong. */
function listed(words: unknown, between: string): string {
    const quoted = (Array.isArray(words) ? words : [words]).map(
        (word) => `“${typeof word === 'string' ? word : JSON.stringify(word)}”`,
    );

    return reveal(quoted.join(between));
}

function nextRun({ active, next_run: next }: Record<string, unknown>): string {
    if (typeof next === 'string') {
        return `Next run: ${next.replace(/(\d)T(\d)/, '$1 $2')}`;
    }

    return active === false ? 'Paused' : '';
}

function routineNames(routines: unknown): string {
    if (!Array.isArray(routines)) {
        return '';
    }

    return routines.length === 0
        ? 'None yet.'
        : routines
              .map(asRecord)
              .map(
                  ({ name, when }) =>
                      `${asText(name)}: ${describeSchedules(when).replaceAll('\n', ', ')}`,
              )
              .join('\n');
}

/** What a call may give away about whoever it's for. They have to see all of it before they say yes. */
function maySay(facts: unknown): string {
    const told = Array.isArray(facts) ? facts.map(asText).filter(Boolean) : [];

    return told.length === 0
        ? 'It says nothing about you besides your name.'
        : `What it may say about you:\n${told.map((fact) => `- ${reveal(fact)}`).join('\n')}`;
}

function marked(mark: string, text: string): string[] {
    return text === '' ? [] : text.split('\n').map((line) => mark + line);
}

function asText(value: unknown): string {
    return typeof value === 'string' ? value : '';
}

function asRecord(value: unknown): Record<string, unknown> {
    return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {};
}

/** The name of a nano as a call gives it, next to its id. The server checks that they belong together. */
function nameOf(nano: unknown): string {
    return nano && typeof nano === 'object' && 'name' in nano ? reveal(asText(nano.name)) : '';
}

function namesOf(nanos: unknown): string {
    return Array.isArray(nanos) ? nanos.map(nameOf).filter(Boolean).join(', ') : '';
}

/** Whose routine a call is about, if it's another nano's. */
function forNano(input: Record<string, unknown>, word: 'for' | 'of'): string {
    const name = nameOf(input.for_nano);

    return name && ` ${word} ${name}`;
}

function groupChanges(input: Record<string, unknown>): string[] {
    const [add, out] = [namesOf(input.add), namesOf(input.take_out)];

    return [
        input.name ? `New name: ${reveal(asText(input.name))}` : '',
        add && `Add ${add}`,
        out && `Take out ${out}`,
    ].filter(Boolean);
}
