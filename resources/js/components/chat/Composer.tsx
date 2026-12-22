import { router, useForm } from '@inertiajs/react';
import { ArrowUpIcon, SquareIcon } from 'lucide-react';
import type { FormEvent, KeyboardEvent } from 'react';

import { Button } from '@/components/ui/button';
import type { Nano } from '@/lib/types';

export default function Composer({ nano, working }: { nano: Nano; working: boolean }) {
    const { data, setData, post, processing, errors } = useForm({ message: '' });
    const empty = data.message.trim() === '';

    function send(event?: FormEvent) {
        event?.preventDefault();

        if (empty || processing) {
            return;
        }

        post(`/nanos/${nano.id}/messages`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => setData('message', ''),
        });
    }

    function sendOnEnter(event: KeyboardEvent) {
        if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
            event.preventDefault();
            send();
        }
    }

    return (
        <form onSubmit={send} className="mx-auto w-full max-w-3xl px-4 pb-4">
            {errors.message && (
                <p role="alert" className="mb-2 text-body-sm text-destructive">
                    {errors.message}
                </p>
            )}
            <div className="flex items-end gap-2 rounded-3xl border bg-card py-1.5 pr-1.5 pl-4 focus-within:border-ring">
                <textarea
                    aria-label={`Message ${nano.name}`}
                    placeholder={`Message ${nano.name}`}
                    value={data.message}
                    rows={1}
                    maxLength={20000}
                    onChange={(event) => setData('message', event.target.value)}
                    onKeyDown={sendOnEnter}
                    className="field-sizing-content max-h-52 min-h-9 flex-1 resize-none bg-transparent py-1.5 text-[16px]/6 outline-none placeholder:text-muted-foreground md:text-body-lg"
                />
                {working && (
                    <Button
                        type="button"
                        variant="secondary"
                        size="icon-lg"
                        aria-label={`Stop ${nano.name}`}
                        className="rounded-full"
                        onClick={() =>
                            router.post(
                                `/nanos/${nano.id}/stop`,
                                {},
                                { preserveScroll: true, preserveState: true },
                            )
                        }
                    >
                        <SquareIcon className="fill-current" />
                    </Button>
                )}
                <Button
                    type="submit"
                    size="icon-lg"
                    aria-label="Send"
                    className="rounded-full"
                    disabled={empty || processing}
                >
                    <ArrowUpIcon />
                </Button>
            </div>
        </form>
    );
}
