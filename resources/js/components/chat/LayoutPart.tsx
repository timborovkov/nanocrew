import { Tabs } from '@base-ui/react/tabs';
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
import type { LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';

import PageCards from '@/components/pages/PageCards';
import PageChart from '@/components/pages/PageChart';
import PageTable from '@/components/pages/PageTable';
import { Badge } from '@/components/ui/badge';
import { segment, segments } from '@/components/ui/segment-variants';
import { hasEdge, inGrids, nameOf } from '@/lib/layouts';
import type { IconName, Part, PartOf } from '@/lib/layouts';
import { otherSite, safeUrl } from '@/lib/markdown';
import { keyed } from '@/lib/pages';
import { cn } from '@/lib/utils';

const ICONS: Record<IconName, LucideIcon> = {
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
/** Those that say something by themselves. */
const MEANS: Partial<Record<IconName, string>> = {
    check: 'Yes',
    star: 'Stars',
    warning: 'Warning',
};
const TONES = { good: 'text-status-working', warning: 'text-warning', bad: 'text-destructive' };

interface Props<Shown = Part> {
    part: Shown;
    /** The layout it's in, which keeps the pictures. */
    layout: number;
}

/** One thing in a laid out answer, with all that's in it. */
export default function LayoutPart({ part, layout }: Props) {
    switch (part.component) {
        case 'Row':
            return <Row part={part} layout={layout} />;
        case 'Column':
        case 'List':
            return (
                <div className="min-w-0 space-y-3">
                    <Parts parts={inGrids(part.children)} layout={layout} />
                </div>
            );
        case 'Card':
            return <Card part={part} layout={layout} />;
        case 'Tabs':
            return <InTabs part={part} layout={layout} />;
        case 'Image':
            return <Picture part={part} layout={layout} />;
        default:
            return <Leaf part={part} />;
    }
}

function Parts({ parts, layout }: { parts: Part[]; layout: number }) {
    return keyed(parts, nameOf).map(({ key, item }) => (
        <LayoutPart key={key} part={item} layout={layout} />
    ));
}

function Row({ part, layout }: Props<PartOf<'Row'>>) {
    const isGrid = part.children.every(hasEdge);

    return (
        <div
            className={
                isGrid
                    ? 'grid grid-cols-[repeat(auto-fit,minmax(min(100%,14rem),1fr))] gap-3'
                    : // A picture beside words is a small one, and columns share the room...
                      'flex flex-wrap items-center gap-x-2 gap-y-1.5 [&>div]:min-w-32 [&>div]:flex-1 [&>img]:w-24'
            }
        >
            <Parts parts={part.children} layout={layout} />
        </div>
    );
}

function Card({ part, layout }: Props<PartOf<'Card'>>) {
    const inside = <LayoutPart part={part.child} layout={layout} />;

    return hasEdge(part.child) ? (
        <div className="min-w-0">{inside}</div>
    ) : (
        <div className="min-w-0 rounded-2xl bg-card p-4 dark:bg-muted">{inside}</div>
    );
}

function InTabs({ part, layout }: Props<PartOf<'Tabs'>>) {
    const tabs = keyed(part.tabs, ({ title }) => title);

    return (
        <Tabs.Root defaultValue={tabs[0]?.key} className="min-w-0 space-y-3">
            <div className="overflow-x-auto">
                <Tabs.List className={segments}>
                    {tabs.map(({ key, item }) => (
                        <Tabs.Tab
                            key={key}
                            value={key}
                            className={cn(
                                segment,
                                'outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset data-active:bg-background data-active:text-foreground',
                            )}
                        >
                            {item.title}
                        </Tabs.Tab>
                    ))}
                </Tabs.List>
            </div>
            {tabs.map(({ key, item }) => (
                <Tabs.Panel
                    key={key}
                    value={key}
                    className="rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                    <LayoutPart part={item.child} layout={layout} />
                </Tabs.Panel>
            ))}
        </Tabs.Root>
    );
}

function Picture({ part, layout }: Props<PartOf<'Image'>>) {
    return (
        part.picture !== null && (
            <img
                src={`/layouts/${layout}/pictures/${part.picture}`}
                alt={part.description}
                loading="lazy"
                className="aspect-3/2 w-full rounded-xl object-cover"
            />
        )
    );
}

type Leaves = Exclude<Part, PartOf<'Row' | 'Column' | 'List' | 'Card' | 'Tabs' | 'Image'>>;

function Leaf({ part }: { part: Leaves }) {
    switch (part.component) {
        case 'Text':
            return <Words part={part} />;
        case 'Icon':
            return <Sign name={part.name} />;
        case 'Badge':
            return (
                <Badge
                    variant="secondary"
                    className={cn(
                        'h-auto max-w-full shrink wrap-anywhere whitespace-normal',
                        part.tone && TONES[part.tone],
                    )}
                >
                    {part.text}
                </Badge>
            );
        case 'Link':
            return <Link part={part} />;
        case 'Table':
            return (
                <Titled title={part.title}>
                    <PageTable
                        name={part.title ?? undefined}
                        columns={part.columns}
                        rows={part.rows}
                    />
                </Titled>
            );
        case 'Chart':
            return (
                <Titled title={part.title}>
                    <PageChart chart={{ ...part, kind: 'chart' }} />
                </Titled>
            );
        case 'Figures':
            return (
                <Titled title={part.title}>
                    <PageCards cards={part.figures} />
                </Titled>
            );
    }
}

function Words({ part }: { part: PartOf<'Text'> }) {
    if (part.variant === 'heading') {
        return (
            <h3 dir="auto" className="text-body-lg font-medium wrap-anywhere">
                {part.text}
            </h3>
        );
    }

    return (
        <p
            dir="auto"
            className={cn(
                'wrap-anywhere whitespace-pre-wrap',
                part.variant === 'caption' ? 'text-body-sm text-muted-foreground' : 'text-body',
            )}
        >
            {part.text}
        </p>
    );
}

function Sign({ name }: { name: IconName }) {
    const Icon = ICONS[name];
    const means = MEANS[name];

    return (
        <Icon
            role={means && 'img'}
            aria-label={means}
            aria-hidden={!means}
            className="size-4 shrink-0 text-muted-foreground"
        />
    );
}

function Link({ part }: { part: PartOf<'Link'> }) {
    const href = safeUrl(part.url);
    const site = otherSite(part.text, href);

    return (
        <p dir="auto" className="text-body wrap-anywhere">
            <a
                href={href || undefined}
                title={href}
                target="_blank"
                rel="noreferrer noopener"
                className="text-link hover:underline pointer-coarse:-my-2 pointer-coarse:inline-block pointer-coarse:py-2"
            >
                {part.text}
            </a>
            {site && <span className="text-label text-muted-foreground"> ({site})</span>}
        </p>
    );
}

function Titled({ title, children }: { title: string | null; children: ReactNode }) {
    return (
        <div className="min-w-0 space-y-2">
            {title && (
                <h3 dir="auto" className="text-body-lg font-medium wrap-anywhere">
                    {title}
                </h3>
            )}
            {children}
        </div>
    );
}
