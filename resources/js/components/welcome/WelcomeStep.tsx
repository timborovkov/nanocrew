import { Link, router, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { Progress } from '@/components/ui/progress';
import { placeOf, stepPath } from '@/lib/setup';
import type { Step } from '@/lib/setup';
import type { SharedProps } from '@/lib/types';

interface Props {
    step: Step;
    steps: Step[];
    title: string;
    about: ReactNode;
    /** Whether there's nothing left to do here, so going on is the main thing. */
    done?: boolean;
    /** What going on without doing it is called. */
    skip?: string;
    children: ReactNode;
}

/** One step of the welcome: what it's about, what to do, and the ways on. */
export default function WelcomeStep({
    step,
    steps,
    title,
    about,
    done,
    skip = 'Skip this step',
    children,
}: Props) {
    const { userName } = usePage<SharedProps>().props;
    const { number, of, before, after } = placeOf(step, steps);

    return (
        <>
            {number === 1 && (
                <p className="mb-8 text-body-lg wrap-anywhere">
                    Welcome, {userName}. A few steps, and your first nano is at work. Any of them
                    can wait.
                </p>
            )}
            {of > 1 && (
                <div className="mb-8 space-y-2">
                    <p className="text-body-sm text-muted-foreground">
                        Step {number} of {of}
                    </p>
                    <Progress value={(number / of) * 100} aria-label="How far you are" />
                </div>
            )}
            <h1 ref={focus} tabIndex={-1} className="mb-2 text-heading1 font-semibold outline-none">
                {title}
            </h1>
            <div className="mb-6 text-body text-muted-foreground">{about}</div>
            {children}
            <footer className="mt-8 flex flex-wrap items-center gap-2">
                {done && after && (
                    <Link href={stepPath(after)} className={buttonVariants({ size: 'lg' })}>
                        Continue
                    </Link>
                )}
                {!done &&
                    (after ? (
                        <Link
                            href={stepPath(after)}
                            className={buttonVariants({
                                size: 'lg',
                                variant: 'ghost',
                                className: '-ml-3',
                            })}
                        >
                            {skip}
                        </Link>
                    ) : (
                        <Button size="lg" variant="ghost" className="-ml-3" onClick={leave}>
                            {skip}
                        </Button>
                    ))}
                {before && (
                    <Link
                        href={stepPath(before)}
                        className={buttonVariants({
                            size: 'lg',
                            variant: 'ghost',
                            className: '-mr-3 ml-auto text-muted-foreground',
                        })}
                    >
                        Back
                    </Link>
                )}
            </footer>
        </>
    );
}

/** End the welcome, wherever they are in it. */
function leave() {
    router.delete('/welcome');
}

/** So a screen reader starts at what's new, and Tab goes on from there. */
function focus(heading: HTMLHeadingElement | null) {
    heading?.focus({ preventScroll: true });
}
