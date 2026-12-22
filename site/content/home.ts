import type { Home } from './home-types'

// The home page's words. Every statement was checked against the code;
// change one only after checking it again.
export const home: Home = {
  hero: {
    title: ['Download a model once.', 'Use it in Ollama, LM Studio and MLX.'],
    lead: 'dedupd is a Mac app that stores each model one time and shares it with all your AI apps. You get your disk space back, and your apps work as before.',
    primary: 'Download for macOS',
    secondary: { label: 'Read the guide', href: '/guide/' },
    note: 'Free and open source. macOS 26 or later on Apple silicon.',
  },
  save: {
    heading: 'One 16 GB model, three apps, 16 GB on disk',
    paragraphs: [
      'Ollama, LM Studio and MLX each keep their own copy of a model. dedupd keeps one copy and gives every app a clone, a macOS file that takes no extra space.',
      'It also finds the models you already have and frees the space their duplicates take.',
    ],
    steps: [
      { heading: 'Find a model', text: 'Search Hugging Face in the app, or paste a link.' },
      { heading: 'Tick your apps', text: 'dedupd downloads the model once and adds it to each app.' },
      { heading: 'Run it', text: 'The model is there the next time you open Ollama or LM Studio.' },
    ],
    example: {
      gb: 16,
      apps: ['Ollama', 'LM Studio', 'MLX'],
      caption: 'The same 16 GB model in three apps. Clones are a feature of APFS, the file system on every Mac.',
    },
  },
  security: {
    heading: 'Every download is checked before your apps get it',
    paragraphs: [
      'Some model files can run code on your Mac. dedupd looks for executables, hidden data, malicious chat templates and files Hugging Face has flagged. Add ClamAV, and it scans for known malware too.',
      'If it finds something serious, the model stays out of your apps until you decide. No scanner can promise that a model is safe, so dedupd shows you exactly what it checked.',
    ],
    checks: [
      { title: 'Before the download', text: 'File names, GGUF and safetensors headers, chat templates and Hugging Face’s scan' },
      { title: 'Download', text: 'Every file must match its published checksum' },
      { title: 'After the download', text: 'The stored files are checked again, and scanned if you use ClamAV' },
      { title: 'Ready in your apps', text: 'Only if nothing serious was found' },
    ],
    caption: 'You can override a stop in the app, with your login password.',
    link: { label: 'See what is checked', href: '/safety/' },
  },
  fit: {
    heading: 'Know what fits your GPU memory before you download',
    paragraphs: [
      'Search results show whether a model fits your Mac, is tight or is too large, and which of your apps can run it. For GGUF models, dedupd recommends the quantization to pick.',
      'The answer is an estimate based on the size of the weights and the memory macOS gives the GPU.',
    ],
    link: { label: 'See supported apps and formats', href: '/compatibility/' },
  },
  keep: {
    heading: 'Your models stay available when Hugging Face is down',
    paragraphs: [
      'Models get removed, and sites go offline. What you have downloaded stays on your Mac, and you can add it to another app without downloading it again.',
      'Short on space? Move a model to an external disk and bring it back when you need it. dedupd never deletes a model by itself.',
    ],
    link: { label: 'How to archive a model', href: '/guide/#archive-to-another-disk' },
  },
}
