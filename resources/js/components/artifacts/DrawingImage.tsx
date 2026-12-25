import { asImage } from '@/lib/artifacts';
import { reveal } from '@/lib/reveal';

interface Props {
    source: string;
    title: string;
    canShow: boolean;
}

export default function DrawingImage({ source, title, canShow }: Props) {
    if (!canShow) {
        return (
            <p className="my-auto py-10 text-center text-body text-muted-foreground">
                This drawing is too complicated to show.
            </p>
        );
    }

    return (
        // Most drawings are made for paper, and black lines are gone on a dark page...
        <div data-theme="light" className="my-auto rounded-xl bg-background p-5 md:p-8 print:p-0">
            <img
                src={asImage(source)}
                alt={reveal(title)}
                className="max-h-[70dvh] w-full object-contain print:max-h-none"
            />
        </div>
    );
}
