// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

import java.util.Vector;
import static com.mascotcapsule.micro3d.v3.Graphics3D.*;

final class MascotCommands {
    static Vector read(Texture[] textures, int x, int y, FigureLayout input, Effect3D inputEffect, int[] words) {
        if (words.length == 0 || words[0] != COMMAND_LIST_VERSION_1_0) {
            throw new IllegalArgumentException("Invalid Micro3D command list version");
        }
        Vector batches = new Vector();
        FigureLayout layout = new FigureLayout(input);
        Light sourceLight = inputEffect.getLight();
        Light light = sourceLight == null ? new Light() : new Light(sourceLight.getParallelLightDirection(),
                sourceLight.getParallelLightIntensity(), sourceLight.getAmbientIntensity());
        Effect3D effect = new Effect3D(sourceLight == null ? null : light, inputEffect.getShadingType(),
                inputEffect.isTransparency(), inputEffect.getSphereTexture());
        effect.setToonParams(inputEffect.getToonThreshold(), inputEffect.getToonHigh(), inputEffect.getToonLow());
        int attributes = ENV_ATTR_LIGHTING | ENV_ATTR_SPHERE_MAP
                | (inputEffect.getShadingType() == Effect3D.TOON_SHADING ? ENV_ATTR_TOON_SHADING : 0)
                | (inputEffect.isTransparency() ? ENV_ATTR_SEMI_TRANSPARENT : 0);
        int textureIndex = 0;
        int clip = -1;
        for (int at = 1; at < words.length;) {
            int word = words[at++];
            int opcode = word & 0xff000000;
            int value = word & 0x00ffffff;
            if (opcode > 0) {
                int size = MascotDraw.verticesPerPrimitive(opcode);
                int count = value >>> 16;
                if (size == 0 || count == 0) throw new IllegalArgumentException("Invalid primitive command");
                int command = opcode | (value & 0xffff);
                int vertices = size * count;
                int payload = vertices * 3 + MascotDraw.normalCount(command, count, vertices)
                        + MascotDraw.coordinateCount(command, count, vertices) + MascotDraw.colorCount(command, count);
                require(words, at, payload);
                Texture texture = textures.length == 0 ? null : textures[textureIndex];
                int enabled = attributes & (ENV_ATTR_LIGHTING | ENV_ATTR_SPHERE_MAP);
                int enabledCommand = command & (~(PATTR_LIGHTING | PATTR_SPHERE_MAP) | enabled);
                MascotDraw draw = new MascotDraw(texture, x, y, layout, effect, enabledCommand, count,
                        words, null, null, null, at);
                if (clip >= 0) {
                    draw.state[34] = 1;
                    System.arraycopy(words, clip, draw.state, 35, 4);
                }
                batches.addElement(draw);
                at += payload;
                continue;
            }
            switch (opcode) {
                case COMMAND_END:
                    return batches;
                case COMMAND_NOP:
                    require(words, at, value);
                    at += value;
                    break;
                case COMMAND_FLUSH:
                    batches.addElement(null);
                    break;
                case COMMAND_ATTRIBUTE:
                    if ((value & ~15) != 0) throw new IllegalArgumentException("Invalid Micro3D attributes");
                    attributes = value;
                    effect.setShadingType((value & ENV_ATTR_TOON_SHADING) != 0 ? Effect3D.TOON_SHADING : Effect3D.NORMAL_SHADING);
                    effect.setTransparency((value & ENV_ATTR_SEMI_TRANSPARENT) != 0);
                    break;
                case COMMAND_CLIP:
                    require(words, at, 4);
                    clip = at;
                    at += 4;
                    break;
                case COMMAND_CENTER:
                    require(words, at, 2);
                    layout.setCenter(words[at], words[at + 1]);
                    at += 2;
                    break;
                case COMMAND_TEXTURE_INDEX:
                    if (value >= textures.length) throw new IllegalArgumentException("Invalid Micro3D texture index");
                    textureIndex = value;
                    break;
                case COMMAND_AFFINE_INDEX:
                    layout.setAffineTrans(input.affineAt(value));
                    break;
                case COMMAND_PARALLEL_SCALE:
                    require(words, at, 2);
                    layout.setScale(words[at], words[at + 1]);
                    at += 2;
                    break;
                case COMMAND_PARALLEL_SIZE:
                    require(words, at, 2);
                    layout.setParallelSize(words[at], words[at + 1]);
                    at += 2;
                    break;
                case COMMAND_PERSPECTIVE_FOV:
                    require(words, at, 3);
                    layout.setPerspective(words[at], words[at + 1], words[at + 2]);
                    at += 3;
                    break;
                case COMMAND_PERSPECTIVE_WH:
                    require(words, at, 4);
                    layout.setPerspective(words[at], words[at + 1], words[at + 2], words[at + 3]);
                    at += 4;
                    break;
                case COMMAND_AMBIENT_LIGHT:
                    require(words, at, 1);
                    light.setAmbientIntensity(words[at++]);
                    effect.setLight(light);
                    break;
                case COMMAND_DIRECTION_LIGHT:
                    require(words, at, 4);
                    light.setParallelLightDirection(new Vector3D(words[at], words[at + 1], words[at + 2]));
                    light.setParallelLightIntensity(words[at + 3]);
                    effect.setLight(light);
                    at += 4;
                    break;
                case COMMAND_THRESHOLD:
                    require(words, at, 3);
                    effect.setToonParams(words[at], words[at + 1], words[at + 2]);
                    at += 3;
                    break;
                default:
                    throw new IllegalArgumentException("Unknown Micro3D command");
            }
        }
        throw new IllegalArgumentException("Missing Micro3D command list terminator");
    }

    private static void require(int[] words, int offset, int count) {
        if (count > words.length - offset) throw new IllegalArgumentException("Truncated Micro3D command");
    }
}
