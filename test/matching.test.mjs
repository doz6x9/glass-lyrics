// Run with: node --test
import test from 'node:test';
import assert from 'node:assert/strict';
import { activeIndex, buildQueries, cleanTitle, parseLrc, pickBest, scoreResult } from '../modules/matching.js';

const song = (trackName, artistName, duration = 200) => ({ trackName, artistName, duration, syncedLyrics: '[00:01.00]x' });

test('cleans video noise but keeps meaningful brackets', () => {
  assert.equal(cleanTitle('Blinding Lights (Official Video)'), 'Blinding Lights');
  assert.equal(cleanTitle("Love Story (Taylor's Version) [Official Lyric Video]"), "Love Story (Taylor's Version)");
  assert.equal(cleanTitle('Closer ft. Halsey'), 'Closer');
  assert.equal(cleanTitle('Hello Official Music Video'), 'Hello');
});

test('searches both title orders', () => {
  const queries = buildQueries({ title: 'The Weeknd - Blinding Lights (Official Video)', author: 'Uploader' });
  assert.deepEqual(queries[0], { artist_name: 'The Weeknd', track_name: 'Blinding Lights' });
  assert.deepEqual(queries[1], { artist_name: 'Blinding Lights', track_name: 'The Weeknd' });
});

test('matches the right song in different title styles', () => {
  const cases = [
    ['The Weeknd - Blinding Lights (Official Video)', 'TheWeekndVEVO', song('Blinding Lights', 'The Weeknd')],
    ['Blinding Lights - The Weeknd', 'Lyrics Channel', song('Blinding Lights', 'The Weeknd')],
    ['Hello', 'Adele - Topic', song('Hello', 'Adele')],
    ["BTS (방탄소년단) 'Dynamite' Official MV", 'HYBE LABELS', song('Dynamite', 'BTS')],
    ['Kesariya - Brahmastra | Ranbir Kapoor | Alia Bhatt | Pritam | Arijit Singh', 'Sony Music India', song('Kesariya', 'Pritam, Arijit Singh')],
    ['YOASOBI「アイドル」 Official Music Video', 'Ayase / YOASOBI', song('アイドル', 'YOASOBI')],
    ['"Tum Hi Ho" Aashiqui 2 Full Song | Aditya Roy Kapur', 'T-Series', song('Tum Hi Ho', 'Arijit Singh')],
    ['Beyoncé - Halo', 'BeyoncéVEVO', song('Halo', 'Beyonce')]
  ];
  for (const [title, author, result] of cases) {
    assert.ok(scoreResult(result, { title, author, duration: 200 }) > 0, title);
  }
});

test('rejects other songs instead of guessing', () => {
  const video = { title: 'The Weeknd - Blinding Lights', author: 'TheWeekndVEVO', duration: 200 };
  assert.equal(pickBest([song('Save Your Tears', 'The Weeknd')], video), null);
  assert.equal(pickBest([song('Unrelated', 'Nobody')], video), null);
  assert.equal(scoreResult(song('Silent', 'Band'), { title: 'Band - Listen', author: 'Band', duration: 200 }), 0);
  assert.equal(scoreResult(song('Hello', 'Someone Else'), { title: 'Hello', author: 'Adele', duration: 200 }), 0);
});

test("an artist's name in the song title is not a title match", () => {
  const video = { title: 'Devon Again - slug (VEVO DSCVR Artists To Watch 2027)', author: 'DevonAgainVEVO', duration: 200 };
  assert.equal(scoreResult(song('Nosebleeds (with Devon Again)', 'Someone, Devon Again'), video), 0);
  assert.equal(scoreResult(song('The Weeknd', 'The Weeknd'), { title: 'The Weeknd - Blinding Lights', author: 'The Weeknd', duration: 200 }), 0);
  assert.ok(scoreResult(song('The Weeknd - Blinding Lights', 'The Weeknd'), { title: 'The Weeknd - Blinding Lights', author: 'x', duration: 200 }) > 0);
  assert.ok(scoreResult(song('Black Sabbath', 'Black Sabbath'), { title: 'Black Sabbath - Black Sabbath', author: 'x', duration: 200 }) > 0);
});

test('prefers the version with the same length', () => {
  const video = { title: 'A-ha - Take On Me', author: 'a-ha', duration: 225 };
  const best = pickBest([song('Take On Me', 'a-ha', 290), song('Take On Me', 'a-ha', 225)], video);
  assert.equal(best.result.duration, 225);
});

test('reads every LRC time precision the same way', () => {
  assert.deepEqual(parseLrc('[00:10.5]a\n[00:20.50]b\n[00:30.500]c').map((l) => l.time), [10.5, 20.5, 30.5]);
});

test('handles repeated stamps, blanks, offsets and word stamps', () => {
  const lines = parseLrc('[ar:x]\n[offset:500]\n[00:10.00][00:20.00]again\n[00:15.00]\n[00:30.00]<00:30.00>one <00:31.00>two');
  assert.deepEqual(lines.map((l) => [l.time, l.text]), [[9.5, 'again'], [14.5, ''], [19.5, 'again'], [29.5, 'one two']]);
  assert.equal(lines[0].endTime, 14.5);
  assert.equal(lines[0].words, undefined);
  assert.deepEqual(lines[3].words, [{ time: 29.5, word: 'one' }, { time: 30.5, word: 'two' }]);
});

test('finds the active line', () => {
  const lines = parseLrc('[00:10.00]a\n[00:20.00]b');
  assert.deepEqual([5, 10, 19.9, 99].map((t) => activeIndex(lines, t)), [-1, 0, 0, 1]);
});
