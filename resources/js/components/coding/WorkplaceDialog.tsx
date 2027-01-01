import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import NanoChoice from '@/components/connections/NanoChoice';
import RepositoryPicker from '@/components/coding/RepositoryPicker';
import Choice from '@/components/Choice';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { AGENTS, AGENT_KEYS } from '@/lib/coding';
import type { CodingAgent, Workplace } from '@/lib/coding';
import { ifOffline } from '@/lib/saves';

const CHOICES = AGENT_KEYS.map((value) => ({ value, label: AGENTS[value].name }));

interface Props {
    /** Who can work already. */
    signedIn: CodingAgent[];
    /** Nothing for a new one. */
    workplace?: Workplace;
    onClose: () => void;
}

/** Adds a code workplace, or changes one. */
export default function WorkplaceDialog({ signedIn, workplace, onClose }: Props) {
    return (
        <Dialog open onOpenChange={(open) => !open && onClose()}>
            <DialogContent size="md">
                <DialogHeader>
                    <DialogTitle>
                        {workplace ? 'Change code workplace' : 'New code workplace'}
                    </DialogTitle>
                    <DialogDescription>
                        The coding agent gets a copy of the repository for each task, with a branch
                        of its own.
                    </DialogDescription>
                </DialogHeader>
                <WorkplaceForm signedIn={signedIn} workplace={workplace} onSaved={onClose} />
            </DialogContent>
        </Dialog>
    );
}

interface FormProps extends Omit<Props, 'onClose'> {
    onSaved: () => void;
}

function WorkplaceForm({ signedIn, workplace, onSaved }: FormProps) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, post, put, processing, errors } = useForm({
        name: workplace?.name ?? '',
        agent: workplace?.agent ?? signedIn[0] ?? 'claude',
        repository: workplace?.repository ?? '',
        branch: workplace?.branch ?? '',
        note: workplace?.note ?? '',
        all_nanos: workplace?.all_nanos ?? true,
        nano_ids: workplace?.nano_ids ?? [],
        asks: workplace?.asks ?? true,
        follows_pulls: workplace?.follows_pulls ?? false,
    });

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);

        const options = { preserveScroll: true, ...ifOffline(setOffline), onSuccess: onSaved };

        if (workplace) {
            put(`/settings/coding/workplaces/${workplace.id}`, options);
        } else {
            post('/settings/coding/workplaces', options);
        }
    }

    return (
        <form onSubmit={save} className="space-y-4">
            <Field label="Name" hint="What you and your nanos call it." error={errors.name}>
                {(control) => (
                    <Input
                        {...control}
                        value={data.name}
                        autoComplete="off"
                        placeholder="Web shop"
                        maxLength={80}
                        required
                        onChange={(event) => setData('name', event.target.value)}
                    />
                )}
            </Field>
            <Field
                label="Who works there"
                hint={
                    signedIn.includes(data.agent)
                        ? undefined
                        : 'Can’t work yet, because you aren’t signed in to it.'
                }
                error={errors.agent}
            >
                {(control) => (
                    <Choice
                        {...control}
                        value={data.agent}
                        options={CHOICES}
                        onChange={(agent) => setData('agent', agent)}
                    />
                )}
            </Field>
            <RepositoryPicker
                value={data.repository}
                error={errors.repository}
                onChange={(repository) => setData('repository', repository)}
            />
            <Field
                label="Branch to start from (optional)"
                hint="Leave it empty for the repository’s default."
                error={errors.branch}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={data.branch}
                        autoComplete="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        maxLength={200}
                        onChange={(event) => setData('branch', event.target.value)}
                    />
                )}
            </Field>
            <Field
                label="What nanos should know (optional)"
                hint="What’s in it, and when to use it."
                error={errors.note}
            >
                {(control) => (
                    <Textarea
                        {...control}
                        value={data.note}
                        maxLength={500}
                        onChange={(event) => setData('note', event.target.value)}
                    />
                )}
            </Field>
            <fieldset className="space-y-2">
                <legend className="mb-2 text-body font-medium">Who may use it</legend>
                <NanoChoice
                    access={{ all_nanos: data.all_nanos, nano_ids: data.nano_ids }}
                    onChange={(access) => setData({ ...data, ...access })}
                />
            </fieldset>
            <SwitchField
                label="Ask me each time"
                hint="You see each task and say yes before the agent starts, in every mode."
                checked={data.asks}
                onChange={(asks) => setData('asks', asks)}
            />
            <SwitchField
                label="Follow pull requests"
                hint="Your nano has the agent fix failed checks, conflicts and what reviewers ask for, up to three times in a row. It tells you when one is ready, and never merges. Needs GitHub connected."
                checked={data.follows_pulls}
                onChange={(follows) => setData('follows_pulls', follows)}
            />
            <Problem text={offline} />
            <DialogFooter>
                <Button type="submit" disabled={processing}>
                    Save
                </Button>
            </DialogFooter>
        </form>
    );
}
