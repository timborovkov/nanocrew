import { Combobox } from '@base-ui/react/combobox';
import { Head, router, usePage } from '@inertiajs/react';
import { CheckIcon, ChevronDownIcon } from 'lucide-react';
import { useState } from 'react';

import { ifOffline, inBackground, inTurn } from '@/lib/saves';
import { timezones } from '@/lib/timezone';
import type { SharedProps } from '@/lib/types';

const readable = (timezone: string) => timezone.replaceAll('_', ' ');

export default function Timezone() {
    const current = usePage<SharedProps>().props.timezone ?? 'UTC';
    const [error, setError] = useState<string>();

    function choose(timezone: string | null) {
        if (!timezone) {
            return;
        }

        setError(undefined);
        inTurn((done) =>
            router.put(
                '/settings/timezone',
                { timezone },
                {
                    ...inBackground,
                    ...ifOffline(setError),
                    onError: (errors) => setError(errors.timezone),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <section aria-labelledby="timezone">
            <Head title="Timezone" />
            <h2 id="timezone" className="mb-1 text-heading3 font-medium">
                Timezone
            </h2>
            <p className="mb-5 text-body text-muted-foreground">
                Routines go by this clock and move along when you change it. A reminder for one set
                time stays at the moment you chose.
            </p>
            <Combobox.Root
                items={timezones(current)}
                itemToStringLabel={readable}
                value={current}
                // Typing on the closed picker would save the first match, before they see it.
                onValueChange={(timezone, { reason }) =>
                    reason === 'item-press' && choose(timezone)
                }
                autoHighlight
            >
                <Combobox.Trigger
                    aria-label={`Timezone: ${readable(current)}`}
                    className="flex h-9 w-full items-center gap-2 rounded-lg border border-input px-3 text-left text-body outline-none hover:bg-accent focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
                >
                    <span className="min-w-0 flex-1 truncate">{readable(current)}</span>
                    <ChevronDownIcon className="size-4 shrink-0 text-muted-foreground" />
                </Combobox.Trigger>
                <Combobox.Portal>
                    <Combobox.Positioner sideOffset={4} align="start" className="isolate z-50">
                        <Combobox.Popup
                            aria-label="Timezone"
                            className="flex max-h-[min(24rem,var(--available-height))] w-(--anchor-width) flex-col rounded-lg bg-popover text-popover-foreground shadow-md ring-1 ring-foreground/10 outline-none"
                        >
                            <Combobox.Input
                                placeholder="Search for a city"
                                aria-label="Search timezones"
                                // off-scale: 16px below md stops iOS Safari zooming into a focused field.
                                className="w-full border-b bg-transparent px-3 py-2 text-[16px]/6 outline-none placeholder:text-muted-foreground md:text-body"
                            />
                            <Combobox.Empty className="text-body-sm text-muted-foreground not-empty:p-3">
                                Nothing matches. Try a large city nearby.
                            </Combobox.Empty>
                            <Combobox.List className="min-h-0 overflow-y-auto overscroll-contain p-1 empty:p-0">
                                {(timezone: string) => (
                                    <Combobox.Item
                                        key={timezone}
                                        value={timezone}
                                        className="flex cursor-default items-center gap-2 rounded-md px-2 py-1.5 text-body outline-none select-none data-highlighted:bg-accent"
                                    >
                                        <span className="min-w-0 flex-1 truncate">
                                            {readable(timezone)}
                                        </span>
                                        <Combobox.ItemIndicator>
                                            <CheckIcon className="size-4" />
                                        </Combobox.ItemIndicator>
                                    </Combobox.Item>
                                )}
                            </Combobox.List>
                        </Combobox.Popup>
                    </Combobox.Positioner>
                </Combobox.Portal>
            </Combobox.Root>
            {error && (
                <p role="alert" className="mt-1.5 text-body-sm text-destructive">
                    {error}
                </p>
            )}
        </section>
    );
}
