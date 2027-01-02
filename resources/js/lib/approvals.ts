import { emailOf } from '@/lib/emails';
import { siteName } from '@/lib/keychain';
import { reveal } from '@/lib/reveal';
import { serviceCall } from '@/lib/tools';
import type {
    ApprovalMode,
    Card,
    Offer,
    Question,
    Rule,
    RuleTarget,
    Service,
    ToolUse,
} from '@/lib/types';

interface Choice {
    label: string;
    detail: string;
    /** The rest of it, for whoever wants to know exactly. */
    more?: { title: string; points: string[] };
}

export const MODE_IDS: ApprovalMode[] = ['ask', 'auto', 'never'];

export const MODES: Record<ApprovalMode, Choice> = {
    ask: {
        label: 'Ask',
        detail: 'You say yes before a nano runs a command, changes a file, or uses the web or a connected tool.',
        more: {
            title: 'What else asks, and what doesn’t',
            points: [
                'Plain searches go ahead without asking.',
                'You say yes before it makes or changes another nano.',
                'Once it has read something from outside, or has a connected tool you haven’t looked at, you also say yes to changes in lists, its routines and its skills, and before it deletes a memory. What it saves to memory then is only marked for you to look at.',
            ],
        },
    },
    auto: {
        label: 'Auto',
        detail: 'A model checks each action against what you asked for. If it isn’t sure, you decide.',
    },
    never: {
        label: 'Never ask',
        detail: 'Nanos act without asking. The routines and skills they set up aren’t checked either, even after reading a web page, and shared ones carry it to all your nanos.',
        more: {
            title: 'What still asks',
            points: [
                'Making or changing another nano.',
                'A connected tool if you set it to, if it’s new or changed, or if it’s for a nano that can’t use it itself.',
                'A login in your keychain or a workplace of a coding agent, unless you turned that off for it.',
                'What you blocked stays blocked.',
            ],
        },
    },
};

/** Whichever of the two leaves more to the owner. */
export function stricter(one: ApprovalMode, other: ApprovalMode): ApprovalMode {
    return MODE_IDS[Math.min(MODE_IDS.indexOf(one), MODE_IDS.indexOf(other))] ?? 'ask';
}

const TOOLS: Record<string, string> = {
    run_command: 'Run commands',
    check_command: 'Check on running commands',
    stop_command: 'Stop running commands',
    read_result: 'Read older results again',
    search_chat: 'Search this chat',
    read_chat: 'Read older messages',
    find_tools: 'Look up more tools',
    write_file: 'Write files',
    edit_file: 'Edit files',
    web_search: 'Search the web',
    open_page: 'Open web pages',
    fetch_page: 'Read web pages without its browser',
    click: 'Click on web pages',
    type_text: 'Type on web pages',
    click_at: 'Click at a point on web pages',
    drag_at: 'Drag things on web pages',
    press_keys: 'Type and press keys on web pages',
    choose: 'Choose from lists on web pages',
    fill_form: 'Fill in forms on web pages',
    upload_file: 'Upload files to web pages',
    list_logins: 'Look at which logins you saved',
    sign_in: 'Sign in with your saved logins',
    request_login: 'Ask you for a login',
    list_payment_cards: 'Look at which payment cards you keep here',
    pay: 'Pay with your cards',
    use_tab: 'Switch and close tabs',
    list_files: 'List files',
    read_file: 'Read files',
    search_files: 'Search files',
    read_page: 'Read the open page',
    see_page: 'Look at the open page',
    scroll_page: 'Scroll the open page',
    see_desktop: 'Look at its desktop',
    use_desktop: 'Use its desktop',
    take_screenshot: 'Take screenshots',
    record_screen: 'Record videos of its screens',
    show_video: 'Show you a video',
    request_takeover: 'Ask you to use its browser',
    remember: 'Save to memory',
    correct_memory: 'Correct its memory',
    forget_memory: 'Delete from memory',
    recall_memory: 'Search its memory',
    create_routine: 'Set up routines',
    change_routine: 'Change its routines',
    delete_routine: 'Delete its routines',
    list_routines: 'Look at its routines',
    ask_nano: 'Ask other nanos',
    tell_nano: 'Tell other nanos something',
    list_nanos: 'Look at the other nanos',
    list_models: 'See which models you have',
    create_nano: 'Make other nanos',
    change_nano: 'Change other nanos',
    set_nano_aside: 'Archive other nanos',
    bring_back_nano: 'Restore other nanos',
    stop_nano: 'Stop other nanos',
    make_group: 'Make groups of nanos',
    change_group: 'Change its groups',
    post_to_group: 'Write to its groups from another chat',
    give_files: 'Give files to you, other nanos and groups',
    start_subagent: 'Start subagents',
    message_subagent: 'Give its subagents more to do',
    look_at_subagents: 'Check on its subagents',
    stop_subagent: 'Stop its subagents',
    finish_goal: 'Say that it’s done with what it keeps at',
    wait_for: 'Wait before it goes on',
    ask_owner: 'Say that it needs you',
    join_meeting: 'Join meetings and hear what’s said',
    leave_meeting: 'Leave meetings',
    read_transcript: 'Read what was said in meetings and calls',
    place_call: 'Call people on the phone',
    read_mail: 'Read what others mail to it',
    answer_mail: 'Answer mail from others',
    make_artifact: 'Make HTML, documents, spreadsheets, code and drawings',
    change_artifact: 'Change its HTML, documents, spreadsheets, code and drawings',
    show_layout: 'Lay out answers in the chat',
    make_page: 'Make pages',
    change_page: 'Change its pages',
    list_pages: 'List artifacts',
    look_at_page: 'Read artifacts',
    answer_comment: 'Answer comments on its artifacts',
    read_artifact_data: 'Read what artifacts remember',
    save_artifact_data: 'Change what its artifacts remember',
    save_picture: 'Save pictures from the web',
    save_linked_file: 'Save files that apps send as links',
    make_picture: 'Make and change pictures',
    make_list: 'Make lists',
    change_list: 'Change lists',
    list_lists: 'Look at which lists there are',
    read_records: 'Read lists',
    save_records: 'Add to lists and change what’s in them',
    delete_records: 'Delete from lists',
    list_tasks: 'Look at the board of tasks',
    look_at_task: 'Read tasks',
    add_task: 'Add tasks to the board',
    change_task: 'Change and move tasks',
    comment_on_task: 'Comment on tasks',
    use_skill: 'Load skills',
    save_skill: 'Save skills',
    change_skill: 'Change skills',
    offer_app: 'Offer apps to connect',
    show_pull_request: 'Show you pull requests',
    ask_question: 'Ask you something',
    report_work: 'Report to your work history',
    start_coding: 'Give a coding agent something to do',
    continue_coding: 'Tell a coding agent more',
    stop_coding: 'Stop a coding agent',
    run_on_computer: 'Run commands on your computers',
    check_on_computer: 'Check on commands on your computers',
    stop_on_computer: 'Stop commands on your computers',
    list_code_workplaces: 'Look at your code workplaces',
    find_repositories: 'Look up your repositories on GitHub',
    add_code_workplace: 'Add code workplaces',
    change_code_workplace: 'Change code workplaces',
    delete_code_workplace: 'Delete code workplaces',
};

export function toolName(tool: string): string {
    return TOOLS[tool] ?? tool;
}

export function ruleName({ kind, value }: RuleTarget): string {
    return kind === 'tool' ? toolName(value) : value;
}

/**
 * The site a rule will be saved for, or nothing if it can't be one. The server has the last word, in
 * `Site::typed` in `src/services/approvals.rs`.
 */
export function ruleSite(text: string, effect: Rule['effect']): string | undefined {
    const typed = text.trim();
    const hasScheme = typed.includes('://');
    const address = hasScheme ? typed : `https://${typed}`;

    if (!URL.canParse(address)) {
        return undefined;
    }

    const { protocol, hostname, port } = new URL(address);
    const host = plainAddress(hostname.replace(/\.+$/, ''));

    if (!/^https?:$/.test(protocol) || !/^[a-z0-9\-._:[\]]+$/.test(host)) {
        return undefined;
    }

    // Only an allowed site keeps its port, and only an unusual one...
    const isUsual = port === '' || (!hasScheme && port === '80');

    return effect !== 'allow' || isUsual ? host : `${host}:${port}`;
}

/** An IPv4 address in IPv6 clothes leads to the same place as the plain one. */
function plainAddress(host: string): string {
    const [, high, low] = /^\[::ffff:([0-9a-f]+):([0-9a-f]+)\]$/.exec(host) ?? [];

    return high && low
        ? [high, low]
              .map((part) => Number.parseInt(part, 16))
              .flatMap((part) => [part >> 8, part & 255])
              .join('.')
        : host;
}

/** Exactly how much a rule covers, so nobody allows more than they meant to. */
export function ruleScope({ kind, value, effect }: RuleTarget & Pick<Rule, 'effect'>): string {
    if (effect === 'block') {
        return kind === 'site'
            ? `No nano can open or read ${value} or sites under it. A command could still reach it.`
            : 'No nano can do this, in any mode.';
    }

    if (effect === 'ask') {
        const sites = value.startsWith('*.')
            ? `sites under ${value.slice(2)}`
            : `${value} or sites under it`;

        return kind === 'site'
            ? `You’re always asked before a nano reads, clicks or types on ${sites}. On Never ask, you’re not.`
            : 'You’re always asked before a nano does this. On Never ask, you’re not.';
    }

    if (kind === 'site') {
        return `Every nano can open and read pages on ${value}, and click, type and send forms there, without asking.`;
    }

    switch (value) {
        case 'run_command':
            return 'Every nano can run any command without asking. That includes commands that delete its files or send data to the internet.';
        case 'use_desktop':
            return 'Every nano can do anything on its desktop without asking. It has a terminal, so that includes any command.';
        case 'write_file':
        case 'edit_file':
            return 'Every nano can change any file on its computer without asking.';
        case 'make_list':
        case 'change_list':
        case 'save_records':
        case 'delete_records':
            return 'Every nano can do this in any list of its space without asking, however many records it changes and even after reading something from outside.';
        case 'save_artifact_data':
            return 'Every nano can change what its own artifacts remember without asking, however much it is and even after reading something from outside.';
        case 'add_task':
        case 'change_task':
        case 'comment_on_task':
            return 'Every nano can do this with any task on the board of its space without asking, even after reading something from outside.';
        case 'web_search':
            return 'Every nano can search for anything without asking, also when the words look private.';
        case 'make_picture':
            return 'Every nano can make pictures with the model you picked without asking, up to 10 for each request. You pay for each.';
        default:
            return 'Every nano can do this on any site without asking.';
    }
}

/** What “Always allow” means for what's on the card, and where to undo it. */
export function offered(offer: Offer, services: Service[]): { name: string; scope: string } {
    if (offer.kind === 'login') {
        const name = siteName(offer.value);

        return {
            name: `sign in on ${name}`,
            scope: `Every nano that may use this login signs in on ${name} without asking. You can undo this in Settings, under Keychain.`,
        };
    }

    if (offer.kind !== 'connected') {
        return {
            name: ruleName(offer),
            scope: `${ruleScope({ ...offer, effect: 'allow' })} You can undo this in Settings, under Approvals.`,
        };
    }

    const use = serviceCall(offer.value, services);
    const [name, tool, call] = use ? [use.name, use.tool, use.call] : ['', offer.value, ''];

    return {
        name: `${tool} on ${name}`,
        scope: `Every nano that can use ${name} can use this tool (${call}) without asking, with any inputs. That also counts when a nano that can’t use it asks one that can. It asks again if the tool changes. You can undo this in Settings, under Apps.`,
    };
}

/** What the card asks. */
export function question(asked: Question[], services: Service[] = []): string {
    const count = asked.length;

    if (asked.every(({ tool }) => tool === 'run_command')) {
        const where = asked.every((one) => one.arguments.on_desktop === true)
            ? ' on its desktop'
            : '';

        return count === 1 ? `Run this command${where}?` : `Run these ${count} commands${where}?`;
    }

    if (asked.every(({ tool }) => MEMORY.has(tool))) {
        return count === 1
            ? 'Allow this change to memory?'
            : `Allow these ${count} changes to memory?`;
    }

    if (count > 1 && asked.every(({ tool }) => tool === 'create_nano')) {
        return `Make these ${count} nanos?`;
    }

    const [only] = asked;

    if (count > 1 || !only) {
        return `Allow these ${count} actions?`;
    }

    const { addresses } = only.arguments;

    if (only.tool === 'save_picture' && Array.isArray(addresses) && addresses.length > 1) {
        return `Save these ${addresses.length} pictures?`;
    }

    const use = serviceCall(only.tool, services);

    if (use && !use.review) {
        const does = emailOf(only.tool, only.arguments)?.does;

        if (does) {
            return `${does === 'send' ? 'Send this email' : 'Save this draft'} with ${use.name}?`;
        }
    }

    return use ? `Use “${use.tool}” on ${use.name}?` : (QUESTIONS[only.tool] ?? 'Allow this?');
}

const QUESTIONS: Record<string, string> = {
    write_file: 'Write this file?',
    edit_file: 'Change this file?',
    read_file: 'Read this file?',
    search_files: 'Search these files?',
    web_search: 'Search for this?',
    join_meeting: 'Join this meeting?',
    place_call: 'Make this call?',
    answer_mail: 'Send this answer?',
    open_page: 'Open this page?',
    fetch_page: 'Read this page?',
    click: 'Click this?',
    type_text: 'Type this?',
    click_at: 'Click here?',
    drag_at: 'Drag this?',
    press_keys: 'Type this?',
    choose: 'Choose this?',
    fill_form: 'Fill this in?',
    upload_file: 'Upload this?',
    sign_in: 'Sign in with this?',
    use_desktop: 'Do this on its desktop?',
    run_on_computer: 'Run this on your computer?',
    start_coding: 'Have a coding agent do this?',
    continue_coding: 'Have a coding agent go on?',
    add_code_workplace: 'Add this code workplace?',
    change_code_workplace: 'Change this code workplace?',
    delete_code_workplace: 'Delete this code workplace?',
    create_routine: 'Set up this routine?',
    change_routine: 'Change this routine?',
    delete_routine: 'Delete this routine?',
    make_artifact: 'Make this artifact?',
    change_artifact: 'Change this artifact?',
    answer_comment: 'Answer the comment with this?',
    show_layout: 'Show you an answer laid out?',
    make_page: 'Make this page?',
    change_page: 'Change this page?',
    save_artifact_data: 'Change what this artifact remembers?',
    save_picture: 'Save this picture?',
    save_linked_file: 'Save the file at this link from an app?',
    make_picture: 'Make this picture? It can cost money.',
    make_list: 'Make this list?',
    change_list: 'Change this list?',
    save_records: 'Save this to a list?',
    delete_records: 'Delete this from a list?',
    add_task: 'Add this task?',
    change_task: 'Change this task?',
    comment_on_task: 'Write this comment?',
    report_work: 'Report this to your work history?',
    save_skill: 'Save this skill?',
    change_skill: 'Change this skill?',
    create_nano: 'Make this nano?',
    change_nano: 'Change this nano?',
    set_nano_aside: 'Archive this nano?',
    bring_back_nano: 'Restore this nano?',
    stop_nano: 'Stop this nano?',
    make_group: 'Make this group?',
    change_group: 'Change this group?',
    post_to_group: 'Write this to the group?',
};

const MEMORY = new Set(['remember', 'correct_memory', 'forget_memory']);
const ROUTINES = new Set(['create_routine', 'change_routine', 'delete_routine']);
const SKILLS = new Set(['save_skill', 'change_skill']);
const RECORDS = new Set([
    'make_list',
    'change_list',
    'save_records',
    'delete_records',
    'save_artifact_data',
]);

/**
 * The card a call waits for. Nothing in a step runs until its owner answers, so that may be a card about
 * another call. Without one, a call that has no result is running or was stopped.
 */
export function cardOf(use: ToolUse, cards: Card[]): Card | undefined {
    return use.output
        ? undefined
        : cards.find(({ message_id: id }) => use.key.startsWith(`${id}-`));
}

/** What else the answer decides. */
export function alsoHeld(count: number): string {
    return count === 1
        ? 'One more action in this step waits for your answer. Deny stops it too.'
        : `${count} more actions in this step wait for your answer. Deny stops them too.`;
}

/**
 * What else a yes can cover for the rest of the request. Nothing, unless all of these say so, about the
 * same list.
 */
export function covered(asked: Question[]): string[] {
    const covers = asked.map(({ list }) => list?.covers);
    const isOneList = new Set(asked.map(({ list }) => list?.list)).size === 1;

    return isOneList && covers.every(Boolean)
        ? [...new Set(covers.map((text) => reveal(text ?? '')))]
        : [];
}

/** Why the owner is asked, once each. A model may have written it, so nothing in it stays hidden. */
export function reasons(asked: Question[]): string[] {
    const given = asked.map(({ tool, reason }) =>
        reason ? reveal(reason) : (outside(tool) ?? ''),
    );

    return [...new Set(given.filter(Boolean))];
}

function outside(tool: string): string | undefined {
    const wanted = MEMORY.has(tool)
        ? 'remembered'
        : ROUTINES.has(tool) || SKILLS.has(tool) || RECORDS.has(tool)
          ? 'done'
          : undefined;

    return (
        wanted &&
        `This chat has content from outside, such as a file, a web page or a connected tool. Check that this is something you want ${wanted}.`
    );
}
