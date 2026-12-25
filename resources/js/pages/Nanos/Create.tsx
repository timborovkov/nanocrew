import { Head, Link, useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import Face from '@/components/Face';
import LookPicker from '@/components/LookPicker';
import PageHeader from '@/components/PageHeader';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { tint } from '@/lib/colors';
import { shrink } from '@/lib/files';
import { STARTERS, switchStarter } from '@/lib/starters';
import type { Profile } from '@/lib/starters';
import type { SharedProps } from '@/lib/types';

export default function Create() {
    const [starter, setStarter] = useState<Profile>(STARTERS[0]);
    const { space } = usePage<SharedProps>().props;
    const { data, setData, post, transform, processing, errors } = useForm<
        Profile & { photo?: File }
    >(STARTERS[0]);
    const [photo, setPhoto] = useState<{ file: File; address: string }>();

    function pick(next: Profile) {
        setData(switchStarter(data, starter, next));
        setStarter(next);
    }

    function setPhotoFile(file: File) {
        setPhoto({ file, address: URL.createObjectURL(file) });
    }

    function create(event: FormEvent) {
        event.preventDefault();
        transform((profile) => ({
            ...profile,
            space_id: space.id,
            ...(photo && { photo: photo.file }),
        }));
        post('/nanos');
    }

    return (
        <div
            style={tint(data.color)}
            className="tinted flex h-full flex-col bg-background transition-colors duration-300"
        >
            <Head title="New nano" />
            <PageHeader>
                <h1 className="flex-1 text-heading3 font-medium">New nano</h1>
                <Link href="/import" className={buttonVariants({ variant: 'ghost' })}>
                    Import instead
                </Link>
            </PageHeader>
            <div className="min-h-0 flex-1 overflow-y-auto p-5 md:p-8">
                <form autoComplete="off" onSubmit={create} className="mx-auto max-w-lg space-y-5">
                    <fieldset>
                        <legend className="mb-2 text-body text-muted-foreground">
                            Pick a starting point, then change anything you like.
                        </legend>
                        <div className="grid grid-cols-3 gap-2 sm:grid-cols-6">
                            {STARTERS.map((option) => (
                                <label
                                    key={option.role}
                                    className="relative flex cursor-pointer flex-col items-center gap-2 rounded-xl border px-1 py-3 text-center text-body-sm hover:bg-accent has-checked:border-ring has-focus-visible:ring-3 has-focus-visible:ring-ring/50"
                                >
                                    <input
                                        type="radio"
                                        name="starter"
                                        className="sr-only"
                                        checked={option === starter}
                                        onChange={() => pick(option)}
                                    />
                                    <Face nano={option} className="size-11" />
                                    {option.role || 'Blank'}
                                </label>
                            ))}
                        </div>
                    </fieldset>
                    <LookPicker
                        look={data}
                        photo={photo?.address}
                        problem={errors.photo}
                        onPick={(look) => {
                            // Only another picture takes the place of their own...
                            if ('picture' in look) {
                                setPhoto(undefined);
                            }

                            setData({ ...data, ...look });
                        }}
                        onPhoto={(file) => void shrink(file).then(setPhotoFile)}
                    />
                    <Field label="Name" error={errors.name}>
                        {(control) => (
                            <Input
                                {...control}
                                size="lg"
                                value={data.name}
                                maxLength={60}
                                required
                                placeholder="Pip"
                                onChange={(event) => setData('name', event.target.value)}
                            />
                        )}
                    </Field>
                    <Field
                        label="Role"
                        hint="A few words, shown under its name."
                        error={errors.role}
                    >
                        {(control) => (
                            <Input
                                {...control}
                                size="lg"
                                value={data.role}
                                maxLength={80}
                                placeholder="Note keeper"
                                onChange={(event) => setData('role', event.target.value)}
                            />
                        )}
                    </Field>
                    <Field label="Instructions" error={errors.job}>
                        {(control) => (
                            <Textarea
                                {...control}
                                value={data.job}
                                maxLength={20000}
                                placeholder="What should it do, and how? You can add this later."
                                className="min-h-32"
                                onChange={(event) => setData('job', event.target.value)}
                            />
                        )}
                    </Field>
                    <Button type="submit" size="lg" disabled={processing}>
                        Create and chat
                    </Button>
                </form>
            </div>
        </div>
    );
}
