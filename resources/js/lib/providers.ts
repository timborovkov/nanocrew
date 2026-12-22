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

export const PROVIDER_IDS = Object.keys(PROVIDERS) as Provider[];
