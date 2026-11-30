<script lang="ts">
  /** Music words, each explained the way you would to a friend who has never made music. */
  const WORDS: [string, string][] = [
    ["Bar", "A short stretch of music, here always four beats long. Count '1, 2, 3, 4' along with a song: that was one bar. The grid shows one bar as 16 squares."],
    ["Beat", "The steady pulse you tap your foot to. Four beats make a bar, and each beat is four squares wide in the grid."],
    ["Step", "One square in the grid: a quarter of a beat. Sixteen of them make a bar."],
    ["BPM (speed)", "Beats per minute: how fast the music goes. 60 is one beat a second (slow), 120 is a normal dance speed, 170 is frantic."],
    ["Pattern", "A short loop, one to four bars long, that you build in the grid. Songs are made by lining patterns up. You have eight: A to H."],
    ["Song view", "The big picture. Each row is a sound, each column a bar, and a letter says which pattern that sound plays there."],
    ["Track (row)", "One sound or instrument with everything that belongs to it: its hits or notes, its volume and its effects."],
    ["Note", "One sound from an instrument at a certain height (pitch), starting at a certain moment and lasting a certain time."],
    ["Pitch", "How high or low a note sounds. A bird is high-pitched, thunder is low-pitched."],
    ["Octave", "The same note, but one 'storey' higher or lower. A man and a child singing the same tune are usually an octave apart."],
    ["Semitone", "The smallest step between two notes on a piano: from one key to the very next one, black keys included. Twelve of them make an octave."],
    ["Key and scale", "A set of notes that sound good together. The piano roll only shows the notes of your song's scale, so everything you click fits. Major sounds happy, minor sounds moody."],
    ["Chord", "Several notes played at the same moment. They sound fuller than one note, and are what gives music its mood."],
    ["Bass", "The lowest notes in the music, the ones you feel in your chest. Usually one deep instrument that follows the kick drum."],
    ["Kick, snare, hi-hat", "The three main drums. The kick is the low thump (boom), the snare is the sharp crack (tak), the hi-hat is the short tick that keeps time (ts)."],
    ["Swing", "Plays every second step a little late, so the beat bounces and shuffles instead of marching like a robot."],
    ["Loudness of a note (velocity)", "How hard a note or drum is hit. Mixing loud and soft hits is what makes a beat feel played by a person."],
    ["Roll", "Two, three or four very quick hits squeezed into one square. The 'trrr' of hi-hats in trap music."],
    ["Synth", "An instrument that makes its sound with electronics instead of strings or air. You choose a basic buzz (the shape) and then sculpt it."],
    ["Shape (waveform)", "The raw sound a synth starts from. Saw is buzzy and bright, square is hollow like an old video game, sine is pure and soft like a whistle."],
    ["Brightness (filter)", "Removes the sharp, buzzy part of a sound. Low brightness sounds muffled, like music from the room next door; high sounds clear and edgy."],
    ["Fade in and fade out (attack and release)", "How a note begins and ends. No fade in: it starts instantly, like a piano. A long fade in swells up, like a violin. Fade out is how long it rings on after you let go."],
    ["Echo (delay)", "The sound repeats, quieter each time, like shouting into a canyon."],
    ["Space (reverb)", "Puts the sound in a room, so it rings on softly after it stops. A little adds depth; a lot sounds like a cathedral."],
    ["Crunch (distortion)", "Pushes the sound until it breaks up, like a guitar amp turned too loud. Louder, dirtier, angrier."],
    ["Pump (sidechain)", "The sound ducks out of the way every time the kick hits, then swells back. It makes dance music breathe and bounce."],
    ["Squash (compressor)", "Turns the loud moments down and then the whole thing up, so quiet details come out and the sound feels fuller and more even."],
    ["Bass and treble (EQ)", "Tone controls like on a stereo: more or less of the low, boomy part and the high, sparkly part of a sound."],
    ["Low cut and high cut", "Low cut removes the deep rumble from a sound, high cut removes the sharp top. Cutting what a sound does not need makes room for the others."],
    ["Chorus", "Adds a slightly wavering copy of the sound, so one instrument seems like several playing together. Wider and richer."],
    ["Lo-fi (bitcrusher)", "Makes the sound gritty and stepped, like an old computer or a cheap toy."],
    ["Wobble (LFO)", "Something that keeps moving back and forth by itself in time with the music: volume pulsing, sound swaying between the speakers, or brightness going 'wow-wow'."],
    ["Sweep (automation)", "A setting that slowly changes during the song by itself, such as a sound fading in, or getting brighter and brighter before the big moment."],
    ["L / R (pan)", "Where a sound sits between your left and right speaker. Spreading sounds apart makes music feel wide."],
    ["Mute and Solo", "Mute (M) silences a row. Solo (S) silences all the others, so you can listen to one row alone."],
    ["Plugin (VST)", "An instrument or effect made by someone else that you install on your computer and use inside this app. Thousands exist, many of them free."],
    ["MIDI", "A way for music gear to say which notes are played, without any sound of its own. A MIDI keyboard sends notes to this app; a MIDI file carries notes to another music program."],
    ["MP3, WAV and FLAC", "Kinds of sound file. MP3 is small and plays everywhere. WAV is full quality and large. FLAC is full quality but smaller."],
    ["Match loudness", "Turns your finished file up or down so it is as loud as other music on streaming services, instead of sounding quiet next to it."],
    ["Mix", "How all the sounds fit together: how loud each is, where it sits, and how they leave room for one another."],
    ["AI assistant (MCP)", "An AI such as Claude can press the buttons of this app for you through a connection called MCP. You say what you want to hear, and watch it build the song."],
  ];

  let search = $state("");
  const shown = $derived(
    WORDS.filter(([word, meaning]) => (word + " " + meaning).toLowerCase().includes(search.trim().toLowerCase())),
  );
</script>

<div class="glossary">
  <input type="search" placeholder="Search a word, like echo or bar" aria-label="Search the word list" bind:value={search} />
  <dl>
    {#each shown as [word, meaning]}
      <div>
        <dt>{word}</dt>
        <dd>{meaning}</dd>
      </div>
    {:else}
      <p>No word like that here. Hover over anything on screen to read what it does.</p>
    {/each}
  </dl>
</div>

<style>
  .glossary {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  input {
    width: min(360px, 100%);
    padding: 8px 12px;
    border: 0;
    border-radius: var(--radius);
    background: var(--well);
    box-shadow: inset 0 0 0 1px var(--line);
    user-select: text;
    -webkit-user-select: text;
  }

  dl {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
    gap: 10px 24px;
    max-height: 42vh;
    margin: 0;
    padding-right: 6px;
    overflow-y: auto;
  }

  dt {
    font-weight: 600;
  }

  dd,
  p {
    margin: 2px 0 0;
    color: var(--soft);
    line-height: 1.45;
  }
</style>
