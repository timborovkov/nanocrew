import { Head, Link, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import MemberPicker, { MIN_MEMBERS } from '@/components/groups/MemberPicker';
import PageHeader from '@/components/PageHeader';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { Input } from '@/components/ui/input';
import { listNames } from '@/lib/teamwork';
import type { SharedProps } from '@/lib/types';

const MAX_NAME = 60;

export default function Create() {
    const { crew } = usePage<SharedProps>().props;
    const { data, setData, post, transform, processing, errors } = useForm({
        name: '',
        nanos: [] as number[],
    });
    // One may have been deleted or archived since they picked it...
    const picked = new Set(data.nanos);
    const members = crew.filter(({ id }) => picked.has(id));
    const nanos = members.map(({ id }) => id);
    const named = [...listNames(members.map(({ name }) => name))]
        .slice(0, MAX_NAME)
        .join('')
        .trimEnd();

    function create(event: FormEvent) {
        event.preventDefault();
        transform(({ name }) => ({ name: name.trim() || named, nanos }));
        post('/groups');
    }

    return (
        <div className="flex h-full flex-col">
            <Head title="New group" />
            <PageHeader>
                <h1 className="text-heading3 font-medium">New group</h1>
            </PageHeader>
            <div data-scroller className="min-h-0 flex-1 overflow-y-auto p-5 md:p-8">
                {crew.length < MIN_MEMBERS ? (
                    <div className="mx-auto max-w-lg space-y-4">
                        <p className="text-body text-muted-foreground">
                            A group needs at least {MIN_MEMBERS} nanos.
                        </p>
                        <Link href="/nanos/new" className={buttonVariants({ size: 'lg' })}>
                            New nano
                        </Link>
                    </div>
                ) : (
                    <form
                        autoComplete="off"
                        onSubmit={create}
                        className="mx-auto max-w-lg space-y-5"
                    >
                        <Field
                            label="Name (optional)"
                            hint="Without one, it’s called after its nanos."
                            error={errors.name}
                        >
                            {(control) => (
                                <Input
                                    {...control}
                                    size="lg"
                                    value={data.name}
                                    maxLength={MAX_NAME}
                                    placeholder={named || 'Launch'}
                                    onChange={(event) => setData('name', event.target.value)}
                                />
                            )}
                        </Field>
                        <MemberPicker
                            nanos={crew}
                            selected={nanos}
                            onChange={(wanted) => setData('nanos', wanted)}
                            error={errors.nanos}
                        />
                        <Button
                            type="submit"
                            size="lg"
                            disabled={processing || nanos.length < MIN_MEMBERS}
                        >
                            Create group
                        </Button>
                    </form>
                )}
            </div>
        </div>
    );
}
