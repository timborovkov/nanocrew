import { Link } from '@inertiajs/react';
import {
    AppWindowIcon,
    BookmarkIcon,
    BookOpenIcon,
    CameraIcon,
    CreditCardIcon,
    ClockIcon,
    CodeXmlIcon,
    FileChartColumnIcon,
    FileDownIcon,
    FileTextIcon,
    FolderIcon,
    GitPullRequestIcon,
    GlobeIcon,
    HandIcon,
    HistoryIcon,
    ImageIcon,
    InfinityIcon,
    KeyRoundIcon,
    LaptopIcon,
    LayoutGridIcon,
    ListIcon,
    PaperclipIcon,
    MailIcon,
    PhoneIcon,
    MessageCircleQuestionMarkIcon,
    MessageSquareTextIcon,
    PlugIcon,
    SearchIcon,
    ShapesIcon,
    SplitIcon,
    SquareKanbanIcon,
    SquareTerminalIcon,
    UsersIcon,
    VideoIcon,
    WrenchIcon,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

import ArtifactCard from '@/components/artifacts/ArtifactCard';
import LaidOut from '@/components/chat/LaidOut';
import NanoLine from '@/components/chat/NanoLine';
import OfferCard from '@/components/chat/OfferCard';
import QuestionCard from '@/components/chat/QuestionCard';
import Sources from '@/components/chat/Sources';
import Files from '@/components/chat/Files';
import EmailInput from '@/components/chat/EmailInput';
import ToolInput from '@/components/chat/ToolInput';
import ToolLine, { ToolStatus, ToolText } from '@/components/chat/ToolLine';
import MadePicture from '@/components/chat/MadePicture';
import Screenshot from '@/components/Screenshot';
import Video from '@/components/Video';
import { logoOf } from '@/lib/appLogos';
import { nanoDeed } from '@/lib/managing';
import { offeredApp } from '@/lib/offers';
import { MAKING, savedPage } from '@/lib/pages';
import { askedQuestion } from '@/lib/questions';
import {
    describeTool,
    givenFiles,
    lineCount,
    placeForSecret,
    shortNote,
    wasStopped,
    whileRunning,
    whyNotRun,
} from '@/lib/tools';
import type { ToolView } from '@/lib/tools';
import type { Question, Service, ToolUse } from '@/lib/types';

const ICONS: Record<string, LucideIcon> = {
    place_call: PhoneIcon,
    read_mail: MailIcon,
    answer_mail: MailIcon,
    run_command: SquareTerminalIcon,
    check_command: SquareTerminalIcon,
    read_transcript: FileTextIcon,
    read_result: FileTextIcon,
    search_chat: SearchIcon,
    read_chat: SearchIcon,
    find_tools: SearchIcon,
    stop_command: SquareTerminalIcon,
    run_on_computer: LaptopIcon,
    check_on_computer: LaptopIcon,
    stop_on_computer: LaptopIcon,
    start_coding: CodeXmlIcon,
    continue_coding: CodeXmlIcon,
    stop_coding: CodeXmlIcon,
    list_code_workplaces: CodeXmlIcon,
    find_repositories: CodeXmlIcon,
    add_code_workplace: CodeXmlIcon,
    change_code_workplace: CodeXmlIcon,
    delete_code_workplace: CodeXmlIcon,
    give_files: PaperclipIcon,
    list_files: FolderIcon,
    read_file: FileTextIcon,
    search_files: SearchIcon,
    write_file: FileTextIcon,
    edit_file: FileTextIcon,
    web_search: SearchIcon,
    fetch_page: GlobeIcon,
    open_page: GlobeIcon,
    read_page: GlobeIcon,
    click: GlobeIcon,
    type_text: GlobeIcon,
    see_page: GlobeIcon,
    scroll_page: GlobeIcon,
    click_at: GlobeIcon,
    see_desktop: AppWindowIcon,
    use_desktop: AppWindowIcon,
    drag_at: GlobeIcon,
    press_keys: GlobeIcon,
    choose: GlobeIcon,
    fill_form: GlobeIcon,
    upload_file: GlobeIcon,
    list_logins: KeyRoundIcon,
    sign_in: KeyRoundIcon,
    request_login: KeyRoundIcon,
    list_payment_cards: CreditCardIcon,
    pay: CreditCardIcon,
    use_tab: GlobeIcon,
    take_screenshot: CameraIcon,
    record_screen: VideoIcon,
    show_video: VideoIcon,
    request_takeover: HandIcon,
    remember: BookmarkIcon,
    correct_memory: BookmarkIcon,
    forget_memory: BookmarkIcon,
    recall_memory: BookmarkIcon,
    create_routine: ClockIcon,
    change_routine: ClockIcon,
    delete_routine: ClockIcon,
    list_routines: ClockIcon,
    make_artifact: ShapesIcon,
    change_artifact: ShapesIcon,
    read_artifact_data: ShapesIcon,
    save_artifact_data: ShapesIcon,
    show_layout: LayoutGridIcon,
    make_page: FileChartColumnIcon,
    change_page: FileChartColumnIcon,
    make_list: ListIcon,
    change_list: ListIcon,
    list_lists: ListIcon,
    read_records: ListIcon,
    save_records: ListIcon,
    delete_records: ListIcon,
    list_tasks: SquareKanbanIcon,
    look_at_task: SquareKanbanIcon,
    add_task: SquareKanbanIcon,
    change_task: SquareKanbanIcon,
    comment_on_task: SquareKanbanIcon,
    answer_comment: MessageSquareTextIcon,
    look_at_page: FileChartColumnIcon,
    list_pages: FileChartColumnIcon,
    save_picture: ImageIcon,
    save_linked_file: FileDownIcon,
    make_picture: ImageIcon,
    use_skill: BookOpenIcon,
    save_skill: BookOpenIcon,
    change_skill: BookOpenIcon,
    list_nanos: UsersIcon,
    list_models: UsersIcon,
    create_nano: UsersIcon,
    change_nano: UsersIcon,
    set_nano_aside: UsersIcon,
    bring_back_nano: UsersIcon,
    stop_nano: UsersIcon,
    make_group: UsersIcon,
    change_group: UsersIcon,
    post_to_group: UsersIcon,
    offer_app: PlugIcon,
    show_pull_request: GitPullRequestIcon,
    ask_question: MessageCircleQuestionMarkIcon,
    report_work: HistoryIcon,
    start_subagent: SplitIcon,
    message_subagent: SplitIcon,
    look_at_subagents: SplitIcon,
    stop_subagent: SplitIcon,
    split_off: SplitIcon,
    finish_goal: InfinityIcon,
    wait_for: InfinityIcon,
    ask_owner: InfinityIcon,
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
    const offer = offeredApp(props.use);
    const deed = nanoDeed(props.use);
    const question = askedQuestion(props.use);
    const files = givenFiles(props.use, props.nanoId);

    if (deed) {
        return <NanoLine deed={deed} />;
    }

    if (question) {
        return <QuestionCard asked={question} />;
    }

    if (props.use.layout) {
        return <LaidOut layout={props.use.layout} />;
    }

    if (files) {
        return (
            <div data-from="tool" className="chat-tool">
                <Files files={files} downloads />
            </div>
        );
    }

    if (offer) {
        return <OfferCard offer={offer} services={props.services} />;
    }

    return page ? (
        <ArtifactCard id={page} made={MAKING.includes(props.use.tool)} />
    ) : (
        <Call {...props} />
    );
}

function Call({ nanoId, use, services, asked, held, working, startingComputer, onOpen }: Props) {
    const view = describeTool(use, services, asked);
    const icon = view.call ? PlugIcon : (ICONS[use.tool] ?? WrenchIcon);
    const isWaiting = Boolean(asked) || held;
    const note = isWaiting ? undefined : shortNote(use);

    if (note) {
        return (
            <ToolLine
                icon={icon}
                title={note}
                onOpen={onOpen}
                status={<PlaceForSecret use={use} />}
            />
        );
    }

    const { command, input, email, output, screenshot, picture, made, video, sources } = view;
    const hasDetails = [input, email, output, screenshot, picture, made, video, sources].some(
        Boolean,
    );

    return (
        <ToolLine
            icon={icon}
            logo={logoOf(view.app)}
            title={titleOf(view)}
            code={command}
            detail={isWaiting ? view.call : undefined}
            pinned={isWaiting}
            running={working && !use.output && !isWaiting}
            open={Boolean(screenshot ?? video ?? made)}
            onOpen={onOpen}
            status={
                isWaiting ? (
                    asked ? (
                        'waiting for you'
                    ) : (
                        'waiting'
                    )
                ) : (
                    <ToolStatus
                        text={statusOf(use, view, working, startingComputer)}
                        busy={working && !use.output}
                    />
                )
            }
        >
            {hasDetails && <Details nanoId={nanoId} view={view} waiting={isWaiting} />}
        </ToolLine>
    );
}

/** The way to where it goes, for what may not go into memory. */
function PlaceForSecret({ use }: Pick<Props, 'use'>) {
    const place = placeForSecret(use);

    return place ? (
        <Link href={place.href} className="text-link hover:underline">
            {place.label}
        </Link>
    ) : null;
}

/** What it does, and how long what goes in is if that doesn't fit on screen. */
function titleOf({ title, email, input = '' }: ToolView): string {
    const lines = lineCount(email?.text ?? input);

    return lines ? `${title} (${lines})` : title;
}

interface DetailsProps {
    nanoId: number;
    view: ToolView;
    waiting: boolean;
}

/** What went in and what came out. */
function Details({ nanoId, view, waiting }: DetailsProps) {
    const {
        call,
        input,
        inputLanguage,
        email,
        output,
        outputLanguage,
        screenshot,
        made,
        video,
        sources,
    } = view;
    const picture = view.picture ?? (screenshot && { id: screenshot, points: [] });

    return (
        <>
            {/* While it waits, its name stands above. After that, only the title would... */}
            {email && !waiting && (
                <p className="font-mono text-label break-all text-muted-foreground">{call}</p>
            )}
            {email && <EmailInput email={email} more={input} />}
            {/* What waits for an answer stays plain. A colour can make part of it look harmless. */}
            {input &&
                !email &&
                (waiting ? (
                    <ToolInput text={input} />
                ) : (
                    <ToolText language={inputLanguage}>{input}</ToolText>
                ))}
            {picture && (
                <Screenshot
                    nanoId={nanoId}
                    {...picture}
                    className="max-h-96 rounded-lg border bg-chat-nano"
                />
            )}
            {made && <MadePicture nanoId={nanoId} {...made} />}
            {video !== undefined && (
                <Video
                    src={`/nanos/${nanoId}/recordings/${video}`}
                    label={view.title}
                    problem="This video isn’t kept any more, or your browser can’t play it."
                    download
                    className="aspect-16/10"
                />
            )}
            {sources && <Sources sources={sources} />}
            {output && <ToolText language={outputLanguage}>{output}</ToolText>}
        </>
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

    if (view.goesOn) {
        return 'still running';
    }

    if (view.exitCode === null) {
        return 'stopped early';
    }

    return view.exitCode ? `exit ${view.exitCode}` : 'done';
}
