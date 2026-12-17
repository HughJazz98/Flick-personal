cmake_minimum_required(VERSION 3.18.1)
project(flickmod_dsp CXX)

add_library(flickmod_dsp SHARED
  jni_bridge.cpp
  pitt_chain.cpp
  dsp/fet_compressor.cpp
  dsp/psycho_bass.cpp
  dsp/limiter.cpp
  dsp/snare_resonance.cpp)

set_target_properties(flickmod_dsp PROPERTIES CXX_STANDARD 17 CXX_STANDARD_REQUIRED ON)
# Same results as the desktop build: no fused multiply-add reordering.
target_compile_options(flickmod_dsp PRIVATE -O2 -ffp-contract=off -fno-exceptions)
target_link_options(flickmod_dsp PRIVATE "-Wl,-z,max-page-size=16384")
