import { Head, Link } from '@inertiajs/react';

import Logo from '@/components/Logo';
import { buttonVariants } from '@/components/ui/button-variants';
import AppsStep from '@/components/welcome/AppsStep';
import ComputerStep from '@/components/welcome/ComputerStep';
import DefaultsStep from '@/components/welcome/DefaultsStep';
import ModelStep from '@/components/welcome/ModelStep';
import NanoStep from '@/components/welcome/NanoStep';
import type { Step, WelcomeProps } from '@/lib/setup';

const STEPS: Record<Step, typeof ModelStep> = {
    model: ModelStep,
    defaults: DefaultsStep,
    computer: ComputerStep,
    apps: AppsStep,
    nano: NanoStep,
};

/** What a new account goes through first. Every step can wait, and the server knows which are done. */
export default function Welcome(props: WelcomeProps) {
    const Current = STEPS[props.step];

    return (
        <div className="min-w-0 flex-1 overflow-y-auto">
            <Head title="Welcome" />
            <div className="mx-auto flex max-w-xl flex-col px-5 pt-[calc(1.25rem+var(--safe-top))] pb-12 md:px-8 md:pt-[calc(3rem+var(--safe-top))]">
                <header className="mb-10 flex items-center justify-between gap-4">
                    <Logo className="h-6" />
                    <Link
                        href="/welcome"
                        method="delete"
                        as="button"
                        className={buttonVariants({
                            variant: 'ghost',
                            className: '-mr-2.5 text-muted-foreground',
                        })}
                    >
                        Do this later
                    </Link>
                </header>
                <Current key={props.step} {...props} />
            </div>
        </div>
    );
}
