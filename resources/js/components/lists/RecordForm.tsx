import { router, usePage } from '@inertiajs/react';
import { useRef, useState } from 'react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import RecordInput from '@/components/lists/RecordInput';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { useOptionalListProp } from '@/lib/feed';
import {
    changed,
    clashes,
    fieldErrors,
    formKey,
    picksOf,
    problemOf,
    RECORD_PROPS,
    shownValue,
} from '@/lib/records';
import type { LinkOption, ListField, ListRecord, Spot, Values } from '@/lib/records';
import { reveal } from '@/lib/reveal';
import { inBackground, orSay } from '@/lib/saves';

interface Props {
    spot: Spot;
    fields: ListField[];
    /** The one to change, as it is right now. Without it, this adds one. */
    record?: ListRecord;
    onDone: () => void;
    onCancel?: () => void;
}

const NOTHING: Values = {};

/** Everything about one record. It keeps only what someone typed, so the rest is always the latest. */
export default function RecordForm({ spot, fields, record, onDone, onCancel }: Props) {
    const values = record?.values ?? NOTHING;
    // What it said when they started...
    const [seen] = useState(values);
    const [edits, setEdits] = useState<Values>(NOTHING);
    const [errors, setErrors] = useState<Record<string, string>>(NOTHING);
    const [saving, setSaving] = useState(false);
    const key = useRef<string>(undefined);
    const options = useOptions(fields);
    const wrong = fieldErrors(errors);
    const contested = clashes(edits, seen, values);
    const problem =
        contested.size > 0
            ? 'Someone changed this too. Look at what it says now, then save again to put yours in its place.'
            : problemOf(errors);

    function save(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        const visit = {
            ...inBackground,
            only: RECORD_PROPS,
            ...orSay((reason) => setErrors({ record: reason })),
            onStart: () => {
                setErrors(NOTHING);
                setSaving(true);
            },
            onFinish: () => setSaving(false),
            onSuccess: () => {
                setEdits(NOTHING);
                key.current = undefined;
                onDone();
            },
            onError: (refused: Record<string, string>) => {
                setErrors(refused);

                // They know it's there now, so the next time they mean one more...
                if ('added' in refused) {
                    key.current = undefined;
                }

                // Get what's there now, to look at before saving again...
                if ('version' in refused || 'page' in refused) {
                    router.reload({ only: ['page', 'shown', 'views'] });
                }
            },
        };
        const body = { revision: spot.revision, block: spot.block, values: changed(edits, values) };

        if (!record) {
            // The same key each time, so what got lost on the way back isn't added twice...
            key.current = key.current ?? formKey();
            router.post(`/pages/${spot.page}/records`, { ...body, key: key.current }, visit);

            return;
        }

        if (Object.keys(body.values).length === 0) {
            onDone();

            return;
        }

        // The version on screen. If there's a newer one they haven't seen, the server says no...
        router.patch(
            `/pages/${spot.page}/records/${record.id}`,
            { ...body, version: record.version },
            visit,
        );
    }

    return (
        <form onSubmit={save} className="space-y-4">
            {fields.map((field) => (
                <Field
                    key={field.id}
                    label={reveal(field.name) + (field.currency ? ` (${field.currency})` : '')}
                    hint={
                        contested.has(field.id)
                            ? `It says now: ${shownValue(field, values[field.id]) || 'nothing'}`
                            : undefined
                    }
                    error={wrong[field.id]}
                >
                    {(control) => (
                        <RecordInput
                            {...control}
                            field={field}
                            picks={picksOf(field, options)}
                            value={edits[field.id] ?? values[field.id] ?? ''}
                            onChange={(value) => setEdits({ ...edits, [field.id]: value })}
                        />
                    )}
                </Field>
            ))}
            <Problem text={problem} />
            <div className="flex justify-end gap-2">
                {onCancel && (
                    <Button type="button" variant="ghost" onClick={onCancel}>
                        Cancel
                    </Button>
                )}
                <Button type="submit" disabled={saving}>
                    {record ? 'Save' : 'Add'}
                </Button>
            </div>
        </form>
    );
}

const OPTIONS = ['options'];

/** What the links of a form can lead to. It's a lot, so it only loads once there's a form for it. */
function useOptions(fields: ListField[]): Record<string, LinkOption[]> | undefined {
    const { props } = usePage<{ options?: Record<string, LinkOption[]> }>();
    const [options, setOptions] = useState(props.options);

    // Other visits don't load this prop, so hold on to the last one...
    if (props.options !== undefined && props.options !== options) {
        setOptions(props.options);
    }

    useOptionalListProp(
        OPTIONS,
        fields.map(({ list }) => list).filter((list) => list !== null),
    );

    return options;
}
