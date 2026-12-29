import { Head, Link } from '@inertiajs/react';

import Field from '@/components/Field';
import LookPicker from '@/components/LookPicker';
import PageHeader from '@/components/PageHeader';
import StarterPicker from '@/components/StarterPicker';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { tint } from '@/lib/colors';
import { shrink } from '@/lib/files';
import { useNewNano } from '@/lib/new-nano';
import { STARTERS } from '@/lib/starters';

export default function Create() {
    const { data, setData, errors, processing, starter, pick, photo, setPhoto, create } =
        useNewNano(STARTERS[0], { keeps: true });

    return (
        <div
            style={tint(data.color)}
            className="tinted flex h-full flex-col bg-background transition-colors duration-200"
        >
            <Head title="New nano" />
            <PageHeader>
                <h1 className="flex-1 text-heading3 font-medium">New nano</h1>
                <Link href="/import" className={buttonVariants({ variant: 'ghost' })}>
                    Import instead
                </Link>
            </PageHeader>
            <div data-scroller className="min-h-0 flex-1 overflow-y-auto p-5 md:p-8">
                <form autoComplete="off" onSubmit={create} className="mx-auto max-w-lg space-y-5">
                    <StarterPicker
                        legend="Pick a starting point, then change anything you like."
                        chosen={starter}
                        onPick={pick}
                    />
                    <LookPicker
                        look={data}
                        photo={photo}
                        problem={errors.photo}
                        onPick={(look) => {
                            // Only another picture takes the place of their own...
                            if ('picture' in look) {
                                setPhoto(undefined);
                            }

                            setData({ ...data, ...look });
                        }}
                        onPhoto={(file) => void shrink(file).then(setPhoto)}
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
