// src/fixtures/index.ts
// Sample programs copied from the repository's examples/ directory. Vite
// inlines them with `?raw`, so the Playground has content without filesystem
// access.
import helloEn from "./hello-en.lo?raw";
import helloRo from "./hello-ro.lo?raw";
import helloAr from "./hello-ar.lo?raw";
import helloJa from "./hello-ja.lo?raw";
import fibonacciEn from "./fibonacci-en.lo?raw";
import fibonacciRo from "./fibonacci-ro.lo?raw";
import whileEn from "./while-en.lo?raw";
import matchEn from "./match-en.lo?raw";

export interface Fixture {
  id: string;
  label: string;
  language: string;
  source: string;
}

export const FIXTURES: Fixture[] = [
  { id: "hello-en", label: "Hello · English", language: "en", source: helloEn },
  { id: "hello-ro", label: "Hello · Română", language: "ro", source: helloRo },
  { id: "hello-ar", label: "Hello · العربية", language: "ar", source: helloAr },
  { id: "hello-ja", label: "Hello · 日本語", language: "ja", source: helloJa },
  { id: "fibonacci-en", label: "Fibonacci · English", language: "en", source: fibonacciEn },
  { id: "fibonacci-ro", label: "Fibonacci · Română", language: "ro", source: fibonacciRo },
  { id: "while-en", label: "While loop · English", language: "en", source: whileEn },
  { id: "match-en", label: "Match · English", language: "en", source: matchEn },
];

export const DEFAULT_FIXTURE = FIXTURES[0];
