import { Combobox } from '@base-ui/react/combobox';
import { router, usePage } from '@inertiajs/react';
import { CheckIcon, ChevronDownIcon } from 'lucide-react';
import { useState } from 'react';

import { Spinner } from '@/components/ui/spinner';
import type { Option, Section } from '@/lib/models';
import { optionKey, sections } from '@/lib/models';
import { inBackground, inTurn } from '@/lib/saves';
import type { ModelGroup } from '@/lib/types';

interface Props {
    label: string;
    /** Where the choice is saved. */
    url: string;
    connectionId: number | null;
    model: string | null;
    /** What the first option is called, which means having no model of its own. */
    fallback: string;
    /** The page's prop with the models to choose from, which is only loaded when the list opens. */
    groups?: 'modelGroups' | 'speakerGroups' | 'liveGroups';
    /** The server's own model, where it has to be picked by name. */
    server?: string | null;
}

/**
 * Names the model in use, and opens a list to choose another. Any page can show it if it has the
 * optional prop that `groups` names.
 */
export default function ModelPicker({
    label,
    url,
    connectionId,
    model,
    fallback,
    groups = 'modelGroups',
    server,
}: Props) {
    const modelGroups = usePage<Partial<Record<typeof groups, ModelGroup[]>>>().props[groups];
    const [query, setQuery] = useState('');
    const [saving, setSaving] = useState(false);
    const [error, setError] = useState<string>();
    const value: Option = {
        key: optionKey(connectionId, model),
        label: model ?? fallback,
        detail: null,
        connectionId,
        model,
    };

    function openChange(open: boolean) {
        if (open) {
            router.reload({ only: [groups] });
        } else {
            setQuery('');
        }
    }

    function choose(option: Option | null) {
        if (!option) {
            return;
        }

        setSaving(true);
        setError(undefined);
        inTurn((done) =>
            router.put(
                url,
                { connection_id: option.connectionId, model: option.model },
                {
                    ...inBackground,
                    onError: (errors) => setError(errors.model),
                    onFinish: () => {
                        setSaving(false);
                        done();
                    },
                },
            ),
        );
    }

    return (
        <div className="space-y-1.5">
            <Combobox.Root
                items={sections(modelGroups ?? [], fallback, query, server)}
                filter={null}
                value={value}
                isItemEqualToValue={(item: Option, chosen: Option) => item.key === chosen.key}
                inputValue={query}
                onInputValueChange={(next, { reason }) => {
                    // Choosing a model would otherwise search for its name...
                    if (reason !== 'item-press') {
                        setQuery(next);
                    }
                }}
                // Typing on the closed picker would save the first match, before they see it.
                onValueChange={(option, { reason }) => reason === 'item-press' && choose(option)}
                onOpenChange={openChange}
                disabled={saving}
                autoHighlight
            >
                <Combobox.Label className="text-body-sm font-medium">{label}</Combobox.Label>
                <Combobox.Trigger className="mt-1.5 flex h-8 w-full items-center gap-2 rounded-lg border border-input px-3 text-left text-body outline-none hover:bg-accent focus-visible:border-ring pointer-coarse:min-h-10 dark:bg-input/30 focus-visible:ring-3 focus-visible:ring-ring/50 disabled:opacity-50">
                    <span className="min-w-0 flex-1 truncate">{value.label}</span>
                    {saving ? (
                        <Spinner />
                    ) : (
                        <ChevronDownIcon className="size-4 shrink-0 text-muted-foreground" />
                    )}
                </Combobox.Trigger>
                <Combobox.Portal>
                    <Combobox.Positioner sideOffset={4} align="start" className="isolate z-50">
                        <Combobox.Popup
                            aria-label={label}
                            className="flex max-h-[min(24rem,var(--available-height))] w-(--anchor-width) min-w-64 flex-col rounded-lg bg-popover text-popover-foreground shadow-md ring-1 ring-foreground/10 outline-none"
                        >
                            <Combobox.Input
                                placeholder="Search, or type a model ID"
                                aria-label="Search models"
                                maxLength={200}
                                // off-scale: 16px below md stops iOS Safari zooming into a focused field.
                                className="w-full border-b bg-transparent px-3 py-2 text-[16px]/6 outline-none placeholder:text-muted-foreground md:text-body"
                            />
                            <Combobox.Empty className="text-body-sm text-muted-foreground not-empty:p-3">
                                Nothing matches. Model IDs have no spaces.
                            </Combobox.Empty>
                            <Combobox.List className="min-h-0 overflow-y-auto overscroll-contain p-1 empty:p-0">
                                {(section: Section) => (
                                    <ModelSection key={section.value} section={section} />
                                )}
                            </Combobox.List>
                            {modelGroups === undefined && (
                                <p className="flex items-center gap-2 px-3 pb-3 text-body-sm text-muted-foreground">
                                    <Spinner /> Loading models
                                </p>
                            )}
                        </Combobox.Popup>
                    </Combobox.Positioner>
                </Combobox.Portal>
            </Combobox.Root>
            {error && (
                <p role="alert" className="text-body-sm text-destructive">
                    {error}
                </p>
            )}
        </div>
    );
}

function ModelSection({ section }: { section: Section }) {
    return (
        <Combobox.Group items={section.items}>
            {section.label && (
                <Combobox.GroupLabel className="px-2 pt-2 pb-1 text-label text-muted-foreground">
                    {section.label}
                </Combobox.GroupLabel>
            )}
            <Combobox.Collection>
                {(option: Option) => (
                    <Combobox.Item
                        key={option.key}
                        value={option}
                        className="flex cursor-default items-center gap-2 rounded-md px-2 py-1.5 text-body outline-none select-none data-highlighted:bg-accent pointer-coarse:min-h-10"
                    >
                        <span className="min-w-0 flex-1">
                            <span className="block truncate">{option.label}</span>
                            {option.detail && (
                                <span className="block truncate text-label text-muted-foreground">
                                    {option.detail}
                                </span>
                            )}
                        </span>
                        <Combobox.ItemIndicator>
                            <CheckIcon className="size-4" />
                        </Combobox.ItemIndicator>
                    </Combobox.Item>
                )}
            </Combobox.Collection>
            {section.more > 0 && (
                <p className="px-2 py-1.5 text-label text-muted-foreground">
                    {section.more} more. Search to find them.
                </p>
            )}
        </Combobox.Group>
    );
}
