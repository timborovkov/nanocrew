import { CircleAlertIcon } from 'lucide-react';

/** Why a nano couldn't go on. */
export default function ChatError({ children }: { children: string }) {
    return (
        <p role="alert" className="flex gap-2 text-body-sm wrap-anywhere text-destructive">
            <CircleAlertIcon aria-hidden="true" className="mt-px size-4 shrink-0" />
            {children}
        </p>
    );
}
