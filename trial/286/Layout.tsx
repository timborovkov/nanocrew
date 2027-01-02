import {
    CalendarIcon,
    CheckIcon,
    ClockIcon,
    InfoIcon,
    MailIcon,
    MapPinIcon,
    PhoneIcon,
    StarIcon,
    TriangleAlertIcon,
    WalletIcon,
} from 'lucide-react';

import PageCards from '@/components/pages/PageCards';
import PageChart from '@/components/pages/PageChart';
import PageTable from '@/components/pages/PageTable';
import { keyed } from '@/lib/pages';
import type { Card, Chart } from '@/lib/pages';
import { cn } from '@/lib/utils';

const ICONS: Record<string, typeof InfoIcon> = {
    calendar: CalendarIcon,
    check: CheckIcon,
    clock: ClockIcon,
    info: InfoIcon,
    location: MapPinIcon,
    mail: MailIcon,
    money: WalletIcon,
    phone: PhoneIcon,
    star: StarIcon,
    warning: TriangleAlertIcon,
};
const TEXT: Record<string, string> = {
    heading: 'text-body-lg font-medium',
    body: 'text-body',
    caption: 'text-body-sm text-muted-foreground',
};
const TONE: Record<string, string> = {
    good: 'text-status-working',
    warning: 'text-warning',
    bad: 'text-destructive',
};

/** What a component may have. The server has checked what each one needs. */
export interface Part {
    component: string;
    children: Part[];
    child: Part;
    tabs: { title: string; child: Part }[];
    text: string;
    variant?: string;
    tone?: string;
    name: string;
    path: string;
    description: string;
    url: string;
    title?: string;
    columns: string[];
    rows: string[][];
    chart: Chart['chart'];
    unit: string | null;
    labels: string[];
    series: Chart['series'];
    figures: Card[];
}

const nameOf = (part: Part) => `${part.component} ${part.title ?? part.text}`;
const each = (parts: Part[]) =>
    keyed(parts, nameOf).map(({ key, item }) => <Layout key={key} part={item} />);

/** Cards that follow each other share a grid, whatever the model put them in. */
function inGrids(parts: Part[]) {
    const runs: Part[][] = [];

    for (const part of parts) {
        const last = runs.at(-1);
        const joins = part.component === 'Card' && last?.[0].component === 'Card';
        if (joins) last?.push(part);
        else runs.push([part]);
    }

    return each(
        runs.map((run) =>
            run.length > 1 ? { ...run[0], component: 'Row', children: run } : run[0],
        ),
    );
}

const Title = ({ of }: { of?: string }) =>
    of ? <h3 className="text-body-lg font-medium">{of}</h3> : null;

function RowPart({ part }: { part: Part }) {
    const isCards = part.children.every((child: Part) => child.component === 'Card');

    return (
        <div
            className={cn(
                isCards
                    ? 'grid grid-cols-[repeat(auto-fit,minmax(min(100%,14rem),1fr))] gap-3'
                    : 'flex flex-wrap items-center gap-2',
            )}
        >
            {each(part.children)}
        </div>
    );
}

function ListPart({ part }: { part: Part }) {
    return <div className="min-w-0 space-y-3">{inGrids(part.children)}</div>;
}

function CardPart({ part }: { part: Part }) {
    return (
        <div className="min-w-0 overflow-hidden rounded-2xl bg-card p-4">
            <Layout part={part.child} />
        </div>
    );
}

function TabsPart({ part }: { part: Part }) {
    return (
        <div className="space-y-4">
            {part.tabs.map((tab: Part) => (
                <div key={tab.title} className="space-y-2">
                    <Title of={tab.title} />
                    <Layout part={tab.child} />
                </div>
            ))}
        </div>
    );
}

function TextPart({ part }: { part: Part }) {
    return (
        <p className={cn('break-words whitespace-pre-wrap', TEXT[part.variant ?? 'body'])}>
            {part.text}
        </p>
    );
}

function ImagePart({ part }: { part: Part }) {
    return (
        <img
            src={`/${part.path.replace('/workspace/', '')}`}
            alt={part.description}
            className="aspect-3/2 w-full rounded-xl object-cover"
        />
    );
}

function IconPart({ part }: { part: Part }) {
    const Icon = ICONS[part.name] ?? InfoIcon;
    return <Icon aria-hidden className="size-4 text-muted-foreground" />;
}

function BadgePart({ part }: { part: Part }) {
    return (
        <span className={cn('rounded-md bg-muted px-2 py-0.5 text-label', TONE[part.tone ?? ''])}>
            {part.text}
        </span>
    );
}

function LinkPart({ part }: { part: Part }) {
    return (
        <a href={part.url} className="text-body text-link underline">
            {part.text}
        </a>
    );
}

function TablePart({ part }: { part: Part }) {
    return (
        <div className="space-y-2">
            <Title of={part.title} />
            <PageTable name={part.title} columns={part.columns} rows={part.rows} />
        </div>
    );
}

function ChartPart({ part }: { part: Part }) {
    return (
        <div className="space-y-2">
            <Title of={part.title} />
            <PageChart chart={{ ...part, kind: 'chart', title: null }} />
        </div>
    );
}

function FiguresPart({ part }: { part: Part }) {
    return (
        <div className="space-y-2">
            <Title of={part.title} />
            <PageCards cards={part.figures} />
        </div>
    );
}

const PARTS: Record<string, typeof RowPart> = {
    Column: ListPart,
    Row: RowPart,
    List: ListPart,
    Card: CardPart,
    Tabs: TabsPart,
    Text: TextPart,
    Image: ImagePart,
    Icon: IconPart,
    Badge: BadgePart,
    Link: LinkPart,
    Table: TablePart,
    Chart: ChartPart,
    Figures: FiguresPart,
};

/** Only for the trial of #286: draws a checked layout with the parts that pages have. */
export default function Layout({ part }: { part: Part }) {
    const Drawn = PARTS[part.component];

    return Drawn ? <Drawn part={part} /> : null;
}
