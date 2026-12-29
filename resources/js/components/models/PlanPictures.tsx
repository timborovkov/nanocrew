import OpenTerminal from '@/components/computer/OpenTerminal';
import { AGENTS, SIGN_IN_PATH, STARTING } from '@/lib/coding';
import type { PictureModel } from '@/lib/types';

/** The button for what a ChatGPT plan still needs before it makes pictures. It goes once that's done. */
export default function PlanPictures({ model }: { model: PictureModel | null }) {
    if (model?.need !== 'sign_in') {
        return null;
    }

    return (
        <OpenTerminal
            label="Sign in to Codex"
            variant="outline"
            path={`${SIGN_IN_PATH}codex`}
            title="Sign in to Codex"
            about={AGENTS.codex.signIn}
            starting={STARTING}
        />
    );
}
