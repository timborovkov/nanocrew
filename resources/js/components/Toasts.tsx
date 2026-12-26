import Toast from '@/components/Toast';
import { hush, useSaid } from '@/lib/toasts';

/** Shows what `say` was given, on whichever page someone is by then. */
export default function Toasts() {
    const said = useSaid();
    const offer = said?.offer;

    return (
        <Toast
            id={said?.id}
            isProblem={said?.isProblem}
            offer={
                offer && {
                    label: offer.label,
                    onTake: () => {
                        hush();
                        offer.onTake();
                    },
                }
            }
            onHide={hush}
        >
            {said && <span className="min-w-0 wrap-anywhere whitespace-normal">{said.text}</span>}
        </Toast>
    );
}
