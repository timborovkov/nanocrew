import type { CSSProperties } from 'react';

import PageTable from '@/components/pages/PageTable';
import {
    MIN_BAR,
    barRoom,
    chartName,
    keyed,
    labelStep,
    linePath,
    scaleOf,
    withUnit,
} from '@/lib/pages';
import type { BarRoom, Chart, Scale, Series } from '@/lib/pages';
import { cn } from '@/lib/utils';

/** Drawn from numbers, with the same numbers in a table for whoever can't read the drawing. */
export default function PageChart({ chart }: { chart: Chart }) {
    const { labels, series, unit } = chart;
    const name = chartName(chart);

    return (
        <figure aria-label={name} className="break-inside-avoid space-y-3 rounded-xl border p-4">
            {chart.chart === 'share' ? (
                <Shares chart={chart} />
            ) : (
                <>
                    {series.length > 1 && (
                        <ul className="flex flex-wrap gap-x-4 gap-y-1 text-body-sm text-muted-foreground">
                            {named(series).map(({ key, item: one, index }) => (
                                <li key={key} className="flex items-center gap-1.5">
                                    <Swatch index={index} /> {one.name}
                                </li>
                            ))}
                        </ul>
                    )}
                    <Plot chart={chart} />
                    <details className="text-body-sm text-muted-foreground print:hidden">
                        <summary className="w-fit cursor-pointer rounded-md outline-none focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:py-2.5">
                            Show the numbers
                        </summary>
                        <div className="mt-2 text-foreground">
                            <PageTable
                                name={name}
                                columns={['', ...series.map((one) => one.name)]}
                                rows={labels.map((label, index) => [
                                    label,
                                    ...series.map(({ values }) => shown(values[index], unit)),
                                ])}
                            />
                        </div>
                    </details>
                </>
            )}
        </figure>
    );
}

function Plot({ chart }: { chart: Chart }) {
    const { labels, series, unit } = chart;
    const scale = scaleOf(chart);
    const room = chart.chart === 'bar' ? barRoom(labels.length, series.length) : undefined;
    const scrolls = room?.scrolls ?? false;

    return (
        <div aria-hidden="true" className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-2 text-label">
            <div className="relative h-56 text-right text-muted-foreground tabular-nums">
                {/* Takes up as much room as the widest number... */}
                <div className="invisible grid h-0">
                    {scale.ticks.map((tick) => (
                        <span key={tick} className="col-start-1 row-start-1 whitespace-nowrap">
                            {withUnit(tick, unit, true)}
                        </span>
                    ))}
                </div>
                {scale.ticks.map((tick) => (
                    <span
                        key={tick}
                        className="absolute right-0 translate-y-1/2 whitespace-nowrap"
                        style={{ bottom: `${scale.at(tick) * 100}%` }}
                    >
                        {withUnit(tick, unit, true)}
                    </span>
                ))}
            </div>
            <div
                className={cn(
                    scrolls &&
                        // Room for the numbers at the top and the bottom, which would be cut off...
                        '-my-2 overflow-x-auto overflow-y-hidden py-2 print:overflow-visible',
                )}
            >
                <div
                    className="min-w-(--room) print:min-w-0"
                    style={style({ '--room': `${room?.total ?? 0}px` })}
                >
                    <div className="relative h-56">
                        {scale.ticks.map((tick) => (
                            <div
                                key={tick}
                                className={cn(
                                    'absolute inset-x-0 border-t',
                                    tick === 0 && 'border-input',
                                )}
                                style={{ bottom: `${scale.at(tick) * 100}%` }}
                            />
                        ))}
                        {room ? (
                            <Bars chart={chart} scale={scale} room={room} />
                        ) : (
                            <Lines chart={chart} scale={scale} />
                        )}
                        <div className="absolute inset-0 flex">
                            {keyed(labels, itself).map(({ key, index }) => (
                                <Column
                                    key={key}
                                    chart={chart}
                                    index={index}
                                    scale={scale}
                                    inside={scrolls}
                                />
                            ))}
                        </div>
                    </div>
                    <Labels
                        labels={labels}
                        most={Math.max(6, Math.floor((room?.total ?? 0) / 60))}
                    />
                </div>
            </div>
        </div>
    );
}

/** As many as fit on a phone, or in the width that the bars need. */
function Labels({ labels, most }: { labels: string[]; most: number }) {
    const step = labels.length > 12 ? labelStep(labels.length, most) : 1;

    return (
        <div className="mt-2 flex text-center text-muted-foreground">
            {keyed(labels, itself).map(({ key, item: label, index }) =>
                index % step === 0 ? (
                    <span
                        key={key}
                        className="min-w-0 flex-1 truncate px-px"
                        style={{ flexGrow: Math.min(step, labels.length - index) }}
                    >
                        {label}
                    </span>
                ) : null,
            )}
        </div>
    );
}

interface BarsProps {
    chart: Chart;
    scale: Scale;
    room: BarRoom;
}

function Bars({ chart: { labels, series, unit }, scale, room }: BarsProps) {
    const zero = scale.at(0);
    // Paper and phones have nothing to point with, so a few bars say what they are...
    const says = series.length === 1 && labels.length <= 8;

    return (
        <div className="absolute inset-0 flex">
            {keyed(labels, itself).map(({ key, index }) => (
                <div key={key} className="flex min-w-0 flex-1 justify-center">
                    <div
                        className={cn(
                            'flex w-3/4 min-w-(--group) justify-center print:min-w-0',
                            room.spaced && 'gap-0.5',
                        )}
                        style={style({ '--group': `${room.group}px` })}
                    >
                        {named(series).map(({ key, item: { values }, index: which }) => {
                            const value = values[index] ?? 0;
                            const end = scale.at(value);

                            return (
                                <div
                                    key={key}
                                    className="relative h-full max-w-6 min-w-(--bar) flex-1 print:min-w-0"
                                    style={style({ '--bar': `${MIN_BAR}px` })}
                                >
                                    <div
                                        className={cn(
                                            'absolute inset-x-0',
                                            value < 0 ? 'rounded-b-sm' : 'rounded-t-sm',
                                        )}
                                        style={{
                                            bottom: `${Math.min(zero, end) * 100}%`,
                                            height: `${Math.abs(end - zero) * 100}%`,
                                            background: color(which),
                                        }}
                                    />
                                    {says && value > 0 && (
                                        <span
                                            className="absolute left-1/2 mb-0.5 -translate-x-1/2 whitespace-nowrap tabular-nums"
                                            style={{ bottom: `${end * 100}%` }}
                                        >
                                            {withUnit(value, unit, true)}
                                        </span>
                                    )}
                                </div>
                            );
                        })}
                    </div>
                </div>
            ))}
        </div>
    );
}

function Lines({ chart: { series }, scale }: { chart: Chart; scale: Scale }) {
    return (
        <>
            <svg
                viewBox="0 0 100 100"
                preserveAspectRatio="none"
                className="absolute inset-0 size-full overflow-visible"
            >
                {named(series).map(({ key, item: { values }, index }) => (
                    <path
                        key={key}
                        d={linePath(values, scale.at)}
                        fill="none"
                        stroke={color(index)}
                        strokeWidth={2}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        vectorEffect="non-scaling-stroke"
                    />
                ))}
            </svg>
            {/* One point has no line, so every end gets a dot... */}
            {named(series).map(({ key, item: { values }, index }) => {
                const last = values.findLastIndex((value) => value !== null);
                const value = values[last];

                return typeof value === 'number' ? (
                    <Dot
                        key={key}
                        series={index}
                        left={(last + 0.5) / values.length}
                        bottom={scale.at(value)}
                    />
                ) : null;
            })}
        </>
    );
}

interface DotProps {
    series: number;
    left: number;
    bottom: number;
    className?: string;
}

function Dot({ series, left, bottom, className }: DotProps) {
    return (
        <span
            className={cn(
                'absolute size-2.5 -translate-x-1/2 translate-y-1/2 rounded-full border-2 border-background',
                className,
            )}
            style={{
                left: `${left * 100}%`,
                bottom: `${bottom * 100}%`,
                background: color(series),
            }}
        />
    );
}

interface ColumnProps {
    chart: Chart;
    index: number;
    scale: Scale;
    /** Whether what it says has to stay within the plot, because the rest is cut off. */
    inside: boolean;
}

/** The whole height above a label, which says what's there when it's pointed at. */
function Column({ chart, index, scale, inside }: ColumnProps) {
    const { labels, series, unit } = chart;
    const place = (index + 0.5) / labels.length;

    return (
        <div className="group relative min-w-0 flex-1">
            <div className="absolute inset-0 hidden rounded-sm bg-accent group-hover:block" />
            {chart.chart === 'line' &&
                named(series).map(({ key, item: { values }, index: which }) => {
                    const value = values[index];

                    return typeof value === 'number' ? (
                        <Dot
                            key={key}
                            series={which}
                            left={0.5}
                            bottom={scale.at(value)}
                            className="hidden group-hover:block"
                        />
                    ) : null;
                })}
            <div
                className={cn(
                    'pointer-events-none absolute z-10 hidden w-max max-w-56 rounded-lg bg-popover px-2.5 py-1.5 text-popover-foreground shadow-md ring-1 ring-foreground/10 group-hover:block',
                    inside ? 'top-0' : 'bottom-full mb-1',
                    place < 0.34 && 'left-0',
                    place > 0.66 && 'right-0',
                    place >= 0.34 && place <= 0.66 && 'left-1/2 -translate-x-1/2',
                )}
            >
                <p className="font-medium break-words">{labels[index]}</p>
                {named(series).map(({ key, item: { values }, index: which }) => (
                    <p key={key} className="flex items-center gap-1.5">
                        <Swatch index={which} />
                        <span className="min-w-0 truncate text-muted-foreground">
                            {series[which]?.name}
                        </span>
                        <span className="ml-auto pl-2 tabular-nums">
                            {shown(values[index], unit)}
                        </span>
                    </p>
                ))}
            </div>
        </div>
    );
}

function Shares({ chart: { labels, series, unit } }: { chart: Chart }) {
    const values = labels.map((_, index) => series[0]?.values[index] ?? 0);
    const whole = values.reduce((sum, value) => sum + value, 0);

    return (
        <>
            <div aria-hidden="true" className="flex h-7 gap-0.5">
                {keyed(values, String).map(({ key, item: value, index }) =>
                    value > 0 ? (
                        <div
                            key={key}
                            className="min-w-0.5 rounded-sm"
                            style={{ flexGrow: value / whole, background: color(index) }}
                        />
                    ) : null,
                )}
            </div>
            <ul className="space-y-1.5 text-body">
                {keyed(labels, itself).map(({ key, item: label, index }) => (
                    <li key={key} className="flex items-baseline gap-2">
                        <Swatch index={index} />
                        <span className="min-w-0 flex-1 break-words">{label}</span>
                        <span className="text-muted-foreground tabular-nums">
                            {shown(values[index], unit)}
                        </span>
                        <span className="w-12 text-right tabular-nums">
                            {percent((values[index] ?? 0) / whole)}
                        </span>
                    </li>
                ))}
            </ul>
        </>
    );
}

/** Two series can have one name, and two labels too. */
function named(series: Series[]) {
    return keyed(series, ({ name }) => name);
}

function itself(label: string): string {
    return label;
}

function Swatch({ index }: { index: number }) {
    return (
        <span
            aria-hidden="true"
            className="size-2.5 shrink-0 rounded-[3px]"
            style={{ background: color(index) }}
        />
    );
}

/** Sizes that a class can still change for paper. */
function style(sizes: Record<`--${string}`, string>): CSSProperties {
    return sizes;
}

function color(series: number): string {
    return `var(--series-${series + 1})`;
}

function shown(value: number | null | undefined, unit: string | null): string {
    return typeof value === 'number' ? withUnit(value, unit) : '–';
}

function percent(part: number): string {
    return part.toLocaleString(undefined, { style: 'percent' });
}
