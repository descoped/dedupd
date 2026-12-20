import type { Home } from './home-types'

// The landing page's words. Every statement was checked against the code;
// change one only after checking it again.
export const home: Home = {
  hero: {
    title: 'One copy of every model, for every app',
    lead: 'dedupd downloads each AI model once and gives Ollama, LM Studio and the Hugging Face tools a clone of it, so a model that three apps use takes the space of one.',
    primary: 'Download for macOS',
    secondary: 'How it works',
    note: 'Free and open source. Needs macOS 26 on a Mac with Apple silicon.',
  },
  save: {
    heading: 'Stop storing the same model three times',
    paragraphs: [
      'Ollama, LM Studio and the Hugging Face cache each keep their own copy of every model. dedupd keeps one and gives each app a clone: a file that shares its data with the original, so each app sees an ordinary file and the disk holds the data once.',
    ],
    steps: [
      { heading: 'Pick a model', text: 'Search Hugging Face in dedupd or paste a link.' },
      {
        heading: 'dedupd downloads it once',
        text: 'It checks every file against its published checksum, and adopts models your apps already hold without changing their files.',
      },
      { heading: 'Each app you tick gets a clone', text: 'No setting is needed in the app.' },
    ],
    example: {
      gb: 16,
      apps: ['Ollama', 'LM Studio', 'HF cache'],
      caption: 'Example: three apps need the same 16 GB model. Without dedupd the disk holds 48 GB. With dedupd it holds 16 GB.',
    },
  },
  security: {
    heading: 'Models are checked before they reach your disk',
    paragraphs: [
      'Anyone can publish a model, and some files can run code when an app loads them. Before it fetches the weights, dedupd reads the file names, headers and chat templates and asks Hugging Face for its own scan result. With ClamAV set up in dedupd, it also scans the files that can hold code.',
      'If it finds something no ordinary model has, the download stops and no app gets the model. Only you can override that, in the app, with your login password. A clean result never means a model is safe.',
    ],
    checks: [
      { title: 'Before the download', text: 'File names, layout, chat template and Hugging Face’s own scan' },
      { title: 'The files are fetched', text: 'Each one is checked against its checksum' },
      { title: 'After the download', text: 'The same look again, and ClamAV if you set it up' },
      { title: 'Activated in your apps', text: 'Only when nothing forbidden was found' },
    ],
    caption: 'A model with a forbidden finding waits where it is. Nothing is placed in an app until you decide.',
    link: { label: 'What dedupd checks, and what it cannot detect', href: '/safety/' },
  },
  fit: {
    heading: 'See what runs on your Mac before you download',
    paragraphs: [
      'dedupd compares each model with your chip and memory and marks it as fits, tight or too large, with the apps that can run it.',
      'These are estimates from file sizes. dedupd does not load a model to try it.',
    ],
  },
  keep: {
    heading: 'Keep your models, and stay in control',
    paragraphs: [
      'dedupd keeps what it downloads. If Hugging Face is unreachable or removes an open model, your tools still get the stored copy. Archive moves a model you rarely use to another disk, and Restore brings it back.',
      'Anything that removes files shows you the list first, and dedupd never overwrites a file an app already has.',
    ],
  },
  cta: {
    heading: 'Get dedupd',
    text: 'It works with Ollama, LM Studio, the Hugging Face tools, MLX tools and llama.cpp. Hugging Face is the only model source today; ModelScope and the command line for Linux are planned.',
    button: 'Download for macOS',
    docs: 'Read the documentation',
  },
}
