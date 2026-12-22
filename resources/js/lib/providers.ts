import type { Provider } from '@/lib/types';

interface Details {
    name: string;
    /** Where people get a key. */
    keyPage: string | null;
    placeholder: string;
}

export const PROVIDERS: Record<Provider, Details> = {
    anthropic: {
        name: 'Anthropic',
        keyPage: 'platform.claude.com/settings/keys',
        placeholder: 'sk-ant-…',
    },
    open_ai: { name: 'OpenAI', keyPage: 'platform.openai.com/api-keys', placeholder: 'sk-…' },
    // Connected by signing in, so it has no key...
    chat_gpt: { name: 'ChatGPT plan', keyPage: null, placeholder: '' },
    open_router: {
        name: 'OpenRouter',
        keyPage: 'openrouter.ai/settings/keys',
        placeholder: 'sk-or-…',
    },
    gemini: { name: 'Google Gemini', keyPage: 'aistudio.google.com/apikey', placeholder: 'AIza…' },
    xai: { name: 'xAI', keyPage: 'console.x.ai', placeholder: 'xai-…' },
    compatible: {
        name: 'Ollama or another server',
        keyPage: null,
        placeholder: '',
    },
};

/** Where people see what they've used, and limit what each app may. */
export const CHATGPT_USAGE = 'https://chatgpt.com/settings/usage';

export const PROVIDER_IDS = Object.keys(PROVIDERS) as Provider[];
