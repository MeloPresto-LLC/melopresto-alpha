// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.jammer
import java.lang.reflect.Modifier
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class JammerNativeRegistrationTest {
    @Test fun preparedStateMethodsExistOnTheExactClassRegisteredByRust() {
        val type=JammerAudioEngine::class.java
        val select=type.getDeclaredMethod("nativeSelectTuningPreset",java.lang.Long.TYPE,Integer.TYPE,java.lang.Long.TYPE)
        val prepare=type.getDeclaredMethod("nativePrepareSnapshotJson",java.lang.Long.TYPE,String::class.java,String::class.java,String::class.java)
        val route=type.getDeclaredMethod("nativeAudioRouteJson",java.lang.Long.TYPE)
        val labels=type.getDeclaredMethod("nativeNotePitchLabelsJson",java.lang.Long.TYPE,String::class.java)
        assertEquals(String::class.java,labels.returnType)
        for(method in listOf(select,prepare,route,labels)) {
            assertTrue(Modifier.isStatic(method.modifiers),"${method.name} must be registered on the outer engine class")
            assertTrue(Modifier.isNative(method.modifiers),"${method.name} must enter the registered Rust implementation")
        }
        // The hosted synthesizer's four entry points, with the argument types Rust registers them by.
        val text=String::class.java
        val long=java.lang.Long.TYPE
        val hostedOpen=type.getDeclaredMethod("nativeHostedSynthOpenJson",long,long,text,text,text,long,java.lang.Boolean.TYPE,text)
        val hostedRelease=type.getDeclaredMethod("nativeHostedSynthRelease",long,long)
        val hostedClose=type.getDeclaredMethod("nativeHostedSynthClose",long,long)
        val int=Integer.TYPE
        val channelOpen=type.getDeclaredMethod("nativeHostedChannelOpen",long)
        val channelClose=type.getDeclaredMethod("nativeHostedChannelClose",long)
        val streamRate=type.getDeclaredMethod("nativeHostedStreamRate",long)
        val channelTake=type.getDeclaredMethod("nativeHostedChannelTake",long,long,IntArray::class.java)
        val channelPlay=type.getDeclaredMethod("nativeHostedChannelPlay",long,long,int,FloatArray::class.java,FloatArray::class.java,int)
        val channelAwait=type.getDeclaredMethod("nativeHostedChannelAwait",long,long,int,int,int,long)
        val channelFadeOut=type.getDeclaredMethod("nativeHostedChannelFadeOut",long,long)
        // The lesson click, the one sound the engine makes itself.
        val click=type.getDeclaredMethod("nativeLessonClick",long,java.lang.Boolean.TYPE)
        assertEquals(Void.TYPE,click.returnType)
        assertEquals(long,channelOpen.returnType)
        assertEquals(int,streamRate.returnType)
        assertEquals(int,channelTake.returnType)
        assertEquals(long,channelPlay.returnType)
        assertEquals(long,channelAwait.returnType)
        for(method in listOf(hostedOpen,hostedRelease,hostedClose,channelOpen,channelClose,streamRate,channelTake,channelPlay,channelAwait,channelFadeOut,click)) {
            assertTrue(Modifier.isStatic(method.modifiers) && Modifier.isNative(method.modifiers),"${method.name} must be registered on the outer engine class")
        }
        assertEquals(text,hostedOpen.returnType)
        // The MIDI port's open takes the route's receiver statement last; the route list is specific to one port and needs no handle.
        val portOpen=type.getDeclaredMethod("nativeMidiPortOpenJson",long,text,text,text,text,text,text)
        val routes=type.getDeclaredMethod("nativeMidiPortRoutesJson",text,text,text,text,text)
        for(method in listOf(portOpen,routes)) {
            assertTrue(Modifier.isStatic(method.modifiers) && Modifier.isNative(method.modifiers),"${method.name} must be registered on the outer engine class")
            assertEquals(text,method.returnType)
        }
        assertEquals(Void.TYPE,hostedRelease.returnType)
        assertEquals(java.lang.Long.TYPE,hostedClose.returnType)
        assertEquals(java.lang.Boolean.TYPE,select.returnType)
        assertEquals(String::class.java,prepare.returnType)
        assertEquals(String::class.java,route.returnType)
    }
}
