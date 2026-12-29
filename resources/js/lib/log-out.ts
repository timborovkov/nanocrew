import { router } from '@inertiajs/react';

import { forgetDictation } from '@/lib/dictation';
import { forgetDrafts } from '@/lib/drafts';
import { forgetVoiceChat } from '@/lib/voice-chat';

export function logOut(): void {
    router.post(
        '/logout',
        {},
        {
            onSuccess: () => {
                forgetDrafts();
                forgetDictation();
                forgetVoiceChat();
            },
        },
    );
}
