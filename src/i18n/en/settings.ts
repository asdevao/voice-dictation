import type { zhSettings } from '../zh/settings';

export const enSettings: Record<keyof typeof zhSettings, string> = {
  // Window & navigation
  'settings.windowTitle': 'Settings',
  'settings.nav.ariaLabel': 'Settings categories',
  'settings.tab.general': 'General',
  'settings.tab.shortcuts': 'Hotkeys',
  'settings.tab.permissions': 'Permissions',
  'settings.tab.services': 'Services',
  'settings.tab.diagnostics': 'Diagnostics',
  'settings.tab.about': 'About',

  // Loading & save feedback
  'settings.loading': 'Loading settings…',
  'settings.status.saving': 'Saving',
  'settings.status.saveFailed': 'Settings weren’t saved. Try again.',

  // Error codes (client & backend)
  'settings.error.invalidHotkey':
    'This key combination is not supported. Try another key or include a modifier.',
  'settings.error.tooManyKeys': 'A shortcut can include at most 3 keys.',
  'settings.error.duplicateBinding': 'This shortcut is already assigned to this action.',
  'settings.error.duplicateHotkey':
    'This shortcut is already used by another action. Choose a different key combination.',
  'settings.error.reservedHotkey':
    'This combination is reserved by the operating system. Choose another shortcut.',
  'settings.error.reservedSystemHotkey':
    'This combination is reserved by the operating system. Choose another shortcut.',
  'settings.error.forbiddenMouseButton':
    'Left and right mouse buttons cannot be used as global shortcuts. Use middle or side buttons instead.',
  'settings.error.noModifierRequired':
    'Regular keys cannot be used alone. Combine with a modifier key or mouse side button.',
  'settings.error.invalidArgument': 'Invalid value. Check your input and try again.',
  'settings.error.invalidSettingsPatch':
    'Could not apply the settings change. Verify the field values.',
  'settings.error.asrUrlInvalid':
    'ASR endpoint URL must start with ws://, wss://, http://, or https://.',
  'settings.error.llmUrlInvalid': 'LLM base URL must start with http:// or https://.',
  'settings.error.baselineCpmInvalid':
    'Typing baseline speed must be a whole number between 1 and 500.',
  'settings.error.notImplemented': 'This action is not available in the current environment.',
  'settings.error.unknown': 'Something went wrong. Please try again.',

  // General tab
  'settings.general.title': 'General',
  'settings.general.cardAriaLabel': 'General settings',
  'settings.general.theme.label': 'Appearance',
  'settings.general.theme.system': 'System',
  'settings.general.theme.light': 'Light',
  'settings.general.theme.dark': 'Dark',
  'settings.general.language.label': 'Language',
  'settings.general.language.zh': '中文',
  'settings.general.language.en': 'English',

  'settings.general.polish.label': 'Smart polishing',
  'settings.general.polish.helpAriaLabel': 'About smart polish',
  'settings.general.polish.helpTitle': 'More natural expression, tailored to you',
  'settings.general.polish.helpBody':
    'When enabled, automatically refines the wording and sentences of your dictation while preserving your meaning, making your expression clearer and smoother. The more you use it, the better it adapts to your style.',
  'settings.general.targetLanguage.label': 'Translation language',
  'settings.general.autoPaste.label': 'Auto paste',
  'settings.general.punctuation.label': 'Punctuation',
  'settings.general.punctuation.smart': 'Smart punctuation',
  'settings.general.punctuation.noTrailingPeriod': 'Omit final period',
  'settings.general.liveTranscript.label': 'Live preview',
  'settings.general.liveTranscript.description': 'Preview dictation and translation as you speak',
  'settings.general.resultDisplay.label': 'Result display',
  'settings.general.resultDisplay.none': "Don't show",
  'settings.general.resultDisplay.dictation': 'Dictation',
  'settings.general.resultDisplay.translation': 'Translation',
  'settings.general.resultDisplay.previewDictationTitle': 'Dictation result',
  'settings.general.resultDisplay.previewTranslationTitle': 'Translation result',
  'settings.general.resultDisplay.previewDictation': 'What did we agree on?',
  'settings.general.resultDisplay.previewTranslation':
    'Can you translate what I say into English?',
  'settings.general.launchAtLogin.label': 'Launch at startup',
  'settings.general.hiddenOnLaunch.label': 'Hide main window at startup',
  'settings.general.hiddenOnLaunch.description':
    'Run in the tray at startup; open the main window from the tray',
  'settings.general.onboarding.label': 'Onboarding',
  'settings.general.onboarding.description':
    'Review permissions, shortcuts, and translation practice',
  'settings.general.onboarding.replay': 'View again',

  'settings.general.section.audio': 'Audio',
  'settings.general.microphone.label': 'Microphone',
  'settings.general.microphone.systemDefault': 'System default',
  'settings.general.microphone.systemDefaultWithName': 'System default ({{name}})',
  'settings.general.microphone.refresh': 'Refresh microphone list',
  'settings.general.microphone.loadError': 'Couldn’t load microphones. Refresh to try again.',

  // Microphone test dialog (opened in place from the general page)
  'settings.micTestDialog.title': 'Microphone test',
  'settings.micTestDialog.close': 'Close microphone test',
  'settings.general.interactionSounds.label': 'Interaction sounds',
  'settings.general.interactionSounds.description':
    'Play sounds for key actions such as starting and stopping.',
  'settings.general.muteOtherAudio.label': 'Mute audio while dictating',
  'settings.general.muteOtherAudio.description':
    'Automatically mute other active audio during voice input.',

  // Shortcuts tab
  'settings.shortcuts.title': 'Hotkeys',
  'settings.shortcuts.cardAriaLabel': 'Hotkey settings',
  'settings.shortcuts.hint': 'Use a keyboard shortcut, middle click, or side button.',
  'settings.shortcuts.dictate.title': 'Voice polish hotkey',
  'settings.shortcuts.dictate.description':
    'Press once to start speaking; press again to finish and type the text.',
  'settings.shortcuts.translate.title': 'Translate hotkey',
  'settings.shortcuts.translate.description': 'Translate speech into the target language',
  'settings.shortcuts.action.dictate': 'Voice polish',
  'settings.shortcuts.action.translate': 'Translate',
  'settings.shortcuts.conflict': '{{action}} already uses this shortcut. Pick a different one.',
  'settings.shortcuts.slot.reRecord': 'Re-record shortcut: {{keys}}',
  'settings.shortcuts.add': 'Add another',
  'settings.shortcuts.remove': 'Remove shortcut',
  'settings.shortcuts.removeDisabled': 'Each feature must still have at least one shortcut.',
  'settings.shortcuts.limitHint': 'Maximum 3 per feature',
  'settings.shortcuts.saving': 'Saving shortcut',
  'settings.shortcuts.capture.addPrompt':
    'Press the new key combination; Escape cancels',
  'settings.shortcuts.capture.reRecordPrompt':
    'Press the replacement shortcut; Escape cancels',
  'settings.shortcuts.capture.cancel': 'Cancel recording',

  // Permissions tab
  'settings.permissions.title': 'Permissions',
  'settings.permissions.cardAriaLabel': 'Permissions',
  'settings.permissions.microphone.label': 'Microphone',
  'settings.permissions.microphone.description':
    'Checks whether the current microphone can record audio.',
  'settings.permissions.granted': 'Enabled',
  'settings.permissions.result.ok': 'Microphone available. Sound was detected.',
  'settings.permissions.result.notFound':
    'No microphone was found. Connect an input device and try again.',
  'settings.permissions.result.noSignal':
    'The microphone stream is available, but no clear sound was detected. Check the input source or run a test.',
  'settings.permissions.result.unavailable':
    'The microphone is unavailable. Check Windows microphone access or whether another app is using it.',
  'settings.permissions.action.check': 'Check microphone',
  'settings.permissions.action.recheck': 'Check again',
  'settings.permissions.action.checking': 'Checking',
  'settings.permissions.action.openSettings': 'Open settings',

  // Services tab
  'settings.services.title': 'Services',
  'settings.services.envHint':
    'Empty fields automatically fall back to local environment variables (VOICEDICTATION_ASR_* and VOICEDICTATION_LLM_*) when configured.',
  'settings.services.asr.title': 'Speech Recognition (ASR)',
  'settings.services.asr.description':
    'Configure streaming speech recognition endpoint and authentication credentials.',
  'settings.services.asr.url.label': 'Endpoint URL',
  'settings.services.asr.url.placeholder': 'e.g. wss://asr.example.com/ws',
  'settings.services.asr.userId.label': 'User ID',
  'settings.services.asr.userId.placeholder': 'Optional; from environment',
  'settings.services.asr.token.label': 'Access token',
  'settings.services.asr.token.placeholder': 'Enter access token',
  'settings.services.asr.notice':
    'Speech recognition depends on the availability of your configured ASR service. Audio is sent only to the endpoint specified here.',
  'settings.services.asr.test': 'Test ASR connection',

  'settings.services.llm.title': 'LLM Polish & Translation',
  'settings.services.llm.description':
    'OpenAI-compatible endpoint used for AI text polish and speech translation.',
  'settings.services.llm.polishEnabled.label': 'Enable AI polish',
  'settings.services.llm.polishEnabled.description':
    'Clean up phrasing and punctuation after dictation finishes.',
  'settings.services.llm.baseUrl.label': 'Base URL',
  'settings.services.llm.baseUrl.placeholder': 'e.g. https://api.example.com/v1',
  'settings.services.llm.apiKey.label': 'API key',
  'settings.services.llm.apiKey.placeholder': 'Enter API key',
  'settings.services.llm.polishModel.label': 'Polish model',
  'settings.services.llm.polishModel.placeholder': 'e.g. gpt-4o-mini',
  'settings.services.llm.translateModel.label': 'Translation model',
  'settings.services.llm.translateModel.placeholder': 'Empty: same as polish model',
  'settings.services.llm.test': 'Test LLM connection',

  'settings.services.save': 'Save service settings',
  'settings.services.reset': 'Discard changes',
  'settings.services.unsaved': 'Unsaved changes',
  'settings.services.testing': 'Testing connection…',
  'settings.services.testOk': 'Connected ({{ms}} ms)',
  'settings.services.testFailed': 'Connection failed ({{ms}} ms)',
  'settings.services.testCode.llmNotConfigured':
    'LLM Base URL or API key is not configured yet. Fill in the fields and try again.',
  'settings.services.testCode.asrNotConfigured':
    'ASR endpoint URL or credentials are not configured yet. Fill in the fields and try again.',

  // Diagnostics tab
  'settings.diagnostics.title': 'Diagnostics',
  'settings.diagnostics.connection.title': 'Connection health',
  'settings.diagnostics.connection.refresh': 'Refresh',
  'settings.diagnostics.metric.lastConnectMs': 'Last connect',
  'settings.diagnostics.metric.firstInterimMs': 'First interim',
  'settings.diagnostics.metric.reconnectCount': 'Reconnects',
  'settings.diagnostics.metric.pendingAudioBytes': 'Pending buffer',
  'settings.diagnostics.metric.none': '—',
  'settings.diagnostics.connection.healthy': 'No recent connection errors',
  'settings.diagnostics.connection.lastErrorLabel': 'Last error',

  'settings.diagnostics.logs.title': 'Application logs',
  'settings.diagnostics.logs.count': '{{shown}} / {{total}} entries',
  'settings.diagnostics.logs.filterLabel': 'Log level',
  'settings.diagnostics.logs.level.all': 'All levels',
  'settings.diagnostics.logs.level.error': 'Error',
  'settings.diagnostics.logs.level.warn': 'Warn',
  'settings.diagnostics.logs.level.info': 'Info',
  'settings.diagnostics.logs.level.debug': 'Debug',
  'settings.diagnostics.logs.level.trace': 'Trace',
  'settings.diagnostics.logs.refresh': 'Refresh',
  'settings.diagnostics.logs.clear': 'Clear view',
  'settings.diagnostics.logs.export': 'Export logs',
  'settings.diagnostics.logs.openDir': 'Open log folder',
  'settings.diagnostics.logs.openExportedFolder': 'Open folder',
  'settings.diagnostics.logs.emptyTitle': 'No log entries',
  'settings.diagnostics.logs.emptyDescription':
    'No application logs match the current filter.',
  'settings.diagnostics.logs.exported': 'Logs exported to {{path}}',
  'settings.diagnostics.logs.cleared': 'Log view cleared',

  'settings.diagnostics.notification.title': 'System notification',
  'settings.diagnostics.notification.description':
    'Send a “Default microphone changed” system notification to check its appearance and the “Open settings” button.',
  'settings.diagnostics.notification.send': 'Send a test notification',
  'settings.diagnostics.notification.sending': 'Sending…',
  'settings.diagnostics.notification.sent': 'Test notification sent',
  'settings.diagnostics.notification.failed': 'Failed to send',

  // About tab
  'settings.about.title': 'About',
  'settings.about.productCardAriaLabel': 'App information',
  'settings.about.versionLabel': 'Version',
  'settings.about.linksCardAriaLabel': 'More information',
  'settings.about.privacy.title': 'Privacy notes',
  'settings.about.privacy.description': 'Learn how we handle and protect your information',
  'settings.about.privacy.body1':
    'Voice input history, custom dictionary entries, settings, and logs stay locally on your device inside the data directory. Nothing is synced to a third-party account server.',
  'settings.about.privacy.body2':
    'External network requests occur only when you dictate, polish, or translate, targeting solely the ASR and LLM endpoints you configure.',
  'settings.about.license.title': 'Open-source licenses',
  'settings.about.license.description':
    'See the open-source components and licenses used by this app',
  'settings.about.license.body':
    'Built with Rust, Tauri, React, and TypeScript. Icons provided by Lucide.',
  'settings.about.paths.dataDir': 'Local data folder',
  'settings.about.paths.openDataDir': 'Open local data folder',
  'settings.about.paths.logDir': 'Logs',
  'settings.about.paths.openLogDir': 'Open log folder',
};
