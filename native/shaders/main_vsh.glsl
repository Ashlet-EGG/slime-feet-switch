#version 460

// Pixel-space quad pipeline (1280x720 virtual canvas).
layout (location = 0) in vec2 inPos;
layout (location = 1) in vec2 inUV;
layout (location = 2) in vec4 inColor;

layout (location = 0) out vec2 outUV;
layout (location = 1) out vec4 outColor;

void main()
{
    // Convert pixel coordinates (origin top-left, y down) into NDC.
    float nx = (inPos.x / 1280.0) * 2.0 - 1.0;
    float ny = 1.0 - (inPos.y / 720.0) * 2.0;
    gl_Position = vec4(nx, ny, 0.0, 1.0);
    outUV = inUV;
    outColor = inColor;
}
