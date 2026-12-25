import { Link, router, usePage } from '@inertiajs/react';

import Face from '@/components/Face';
import Field from '@/components/Field';
import StarterPicker from '@/components/StarterPicker';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import WelcomeStep from '@/components/welcome/WelcomeStep';
import { tint } from '@/lib/colors';
import { useNewNano } from '@/lib/new-nano';
import type { WelcomeProps } from '@/lib/setup';
import { STARTERS } from '@/lib/starters';
import type { Member, SharedProps } from '@/lib/types';

const [BLANK, FIRST = BLANK] = STARTERS;

/** Hires someone's first nano, or opens one their space already has. */
export default function NanoStep({ step, steps }: WelcomeProps) {
    const { crew, space } = usePage<SharedProps>().props;
    const { data, setData, errors, processing, starter, pick, create } = useNewNano(FIRST);
    const [instruction] = data.job.split('\n\n');

    return (
        <WelcomeStep
            step={step}
            steps={steps}
            title={crew.length > 0 ? 'Meet your crew' : 'Hire your first nano'}
            about={
                <p>
                    Each nano has one job, its own memory and its own computer. You talk to it as
                    you would to a colleague.
                </p>
            }
        >
            {crew.length > 0 && <Crew crew={crew} space={space.name} />}
            <form
                autoComplete="off"
                style={tint(data.color)}
                className="tinted space-y-5"
                onSubmit={create}
            >
                {crew.length > 0 && (
                    <h2 className="text-body-lg font-medium">Or hire one of your own</h2>
                )}
                <StarterPicker legend="What should it do?" chosen={starter} onPick={pick} />
                <p className="text-body-sm text-muted-foreground">
                    {instruction
                        ? `Its instructions begin like this: “${instruction}” You can change them later.`
                        : 'It starts without instructions. Tell it in the chat what you need.'}
                </p>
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
                <Button type="submit" size="lg" disabled={processing}>
                    Create and chat
                </Button>
            </form>
            <p className="mt-6 text-body-sm text-muted-foreground">
                Do you have a bot in another app?{' '}
                <Link href="/import" className="text-link hover:underline">
                    Bring it over
                </Link>{' '}
                with its instructions and memory.
            </p>
        </WelcomeStep>
    );
}

function Crew({ crew, space }: { crew: Member[]; space: string }) {
    function open(id: number) {
        router.delete('/welcome', { onSuccess: () => router.visit(`/nanos/${id}`) });
    }

    return (
        <section aria-labelledby="crew" className="mb-8">
            <h2 id="crew" className="mb-2 text-body-lg font-medium">
                Already in {space}
            </h2>
            <ul className="-mx-2.5 max-h-72 overflow-y-auto">
                {crew.map((nano) => (
                    <li key={nano.id}>
                        <button
                            type="button"
                            className="flex w-full items-center gap-3 rounded-xl px-2.5 py-2 text-left outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
                            onClick={() => open(nano.id)}
                        >
                            <Face nano={nano} />
                            <span className="min-w-0 flex-1">
                                <span className="block truncate text-body font-medium">
                                    {nano.name}
                                </span>
                                <span className="block truncate text-body-sm text-muted-foreground">
                                    {nano.role}
                                </span>
                            </span>
                            <span className="text-body-sm text-muted-foreground">Open chat</span>
                        </button>
                    </li>
                ))}
            </ul>
        </section>
    );
}
