import {
    BookmarkIcon,
    BookOpenIcon,
    CameraIcon,
    ClockIcon,
    FileChartColumnIcon,
    FileTextIcon,
    FolderIcon,
    GlobeIcon,
    HandIcon,
    ImageIcon,
    PlugIcon,
    SquareTerminalIcon,
    WrenchIcon,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

import ToolInput from '@/components/chat/ToolInput';
import ToolLine, { ToolText } from '@/components/chat/ToolLine';
import PageCard from '@/components/pages/PageCard';
import Screenshot from '@/components/Screenshot';
import { Spinner } from '@/components/ui/spinner';
import { savedPage } from '@/lib/pages';
import {
    describeTool,
    lineCount,
    shortNote,
    wasStopped,
    whileRunning,
    whyNotRun,
} from '@/lib/tools';
import type { ToolView } from '@/lib/tools';
import type { Question, Service, ToolUse } from '@/lib/types';

const ICONS: Record<string, LucideIcon> = {
    run_command: SquareTerminalIcon,
    list_files: FolderIcon,
    read_file: FileTextIcon,
    write_file: FileTextIcon,
    edit_file: FileTextIcon,
    open_page: GlobeIcon,
    read_page: GlobeIcon,
    click: GlobeIcon,
    type_text: GlobeIcon,
    take_screenshot: CameraIcon,
    request_takeover: HandIcon,
    remember: BookmarkIcon,
    correct_memory: BookmarkIcon,
    forget_memory: BookmarkIcon,
    recall_memory: BookmarkIcon,
    create_routine: ClockIcon,
    change_routine: ClockIcon,
    delete_routine: ClockIcon,
    list_routines: ClockIcon,
    make_page: FileChartColumnIcon,
    change_page: FileChartColumnIcon,
    look_at_page: FileChartColumnIcon,
    list_pages: FileChartColumnIcon,
    save_picture: ImageIcon,
    use_skill: BookOpenIcon,
    save_skill: BookOpenIcon,
    change_skill: BookOpenIcon,
};

interface Props {
    nanoId: number;
    use: ToolUse;
    services: Service[];
    /** Set while its owner has to answer it. */
    asked?: Question;
    /** Whether it waits because something else in its step does. */
    held: boolean;
    /** Whether the nano is still at it. A call left without a result is over once it stops. */
    working: boolean;
    startingComputer: boolean;
    /** Called when someone looks into it. */
    onOpen: () => void;
}

export default function ToolBlock(props: Props) {
    const page = savedPage(props.use);

    return page ? (
        <PageCard id={page} made={props.use.tool === 'make_page'} />
    ) : (
        <Call {...props} />
    );
}

function Call({ nanoId, use, services, asked, held, working, startingComputer, onOpen }: Props) {
    const view = describeTool(use, services, asked?.entry, asked?.skill);
    const icon = view.call ? PlugIcon : (ICONS[use.tool] ?? WrenchIcon);
    const isWaiting = Boolean(asked) || held;
    const note = isWaiting ? undefined : shortNote(use);

    if (note) {
        return <ToolLine icon={icon} title={note} onOpen={onOpen} />;
    }

    const { title, command, input, output, screenshot } = view;
    const lines = lineCount(input ?? '');

    return (
        <ToolLine
            icon={icon}
            title={lines ? `${title} (${lines})` : title}
            code={command}
            detail={isWaiting ? view.call : undefined}
            pinned={isWaiting}
            open={Boolean(screenshot)}
            onOpen={onOpen}
            status={
                isWaiting ? (
                    asked ? (
                        'waiting for you'
                    ) : (
                        'waiting'
                    )
                ) : (
                    <Status
                        text={statusOf(use, view, working, startingComputer)}
                        busy={working && !use.output}
                    />
                )
            }
        >
            {(input || output || screenshot) && (
                <Details nanoId={nanoId} view={view} waiting={isWaiting} />
            )}
        </ToolLine>
    );
}

interface DetailsProps {
    nanoId: number;
    view: ToolView;
    waiting: boolean;
}

/** What went in and what came out. */
function Details({ nanoId, view, waiting }: DetailsProps) {
    const { input, inputLanguage, output, outputLanguage, screenshot } = view;

    return (
        <>
            {/* What waits for an answer stays plain. A colour can make part of it look harmless. */}
            {input &&
                (waiting ? (
                    <ToolInput text={input} />
                ) : (
                    <ToolText language={inputLanguage}>{input}</ToolText>
                ))}
            {screenshot && (
                <Screenshot
                    nanoId={nanoId}
                    id={screenshot}
                    className="max-h-96 rounded-lg border bg-chat-nano"
                />
            )}
            {output && <ToolText language={outputLanguage}>{output}</ToolText>}
        </>
    );
}

function Status({ text, busy }: { text: string; busy: boolean }) {
    if (text === 'done') {
        return <span className="sr-only">done</span>;
    }

    return busy ? (
        <span className="flex items-center gap-1.5">
            <Spinner className="size-3" /> {text}
        </span>
    ) : (
        <span className="text-warning">{text}</span>
    );
}

function statusOf(
    use: ToolUse,
    view: ToolView,
    working: boolean,
    startingComputer: boolean,
): string {
    const reason = whyNotRun(use);

    if (reason) {
        return reason;
    }

    if (wasStopped(use)) {
        return 'stopped';
    }

    if (use.failed) {
        return 'failed';
    }

    if (!use.output) {
        return working ? whileRunning(use, startingComputer) : 'stopped';
    }

    if (view.exitCode === null) {
        return 'stopped early';
    }

    return view.exitCode ? `exit ${view.exitCode}` : 'done';
}
